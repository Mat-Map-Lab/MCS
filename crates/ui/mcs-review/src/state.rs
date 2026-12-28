//! The flight log open and what the log panels share of it (src/logReview/reviewStore.ts,
//! core/openLog.ts, timeline.ts): what is plotted, the stretch shown, the moment pointed at, the
//! selection, the bookmarks, the log playing. Reading and long sums happen on threads, which send
//! back what to change.

use mcs_ui::bidi::unmarked;
use mcs_ui::tr;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use mcs_dataflash::log::{ReviewMissionEvent, ReviewText};
use mcs_dataflash::series::{self as crate_series, ReviewFit};
use mcs_param_docs::log_meta::{self, LogDocs};
use mcs_param_docs::param_meta::{self, MetaSet};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::open_log::{self, LogSource, OpenLog};
use mcs_vehicle::playback::{PlaybackStatus, Player};
use serde::{Deserialize, Serialize};

use super::series::Series;
use super::summary::{self, LogFormat, Summary, TlogMatch, file_name};
use mcs_pages::copies::CopyId;
use mcs_pages::messages::Inbox;
use mcs_pages::screen::Screen;
use mcs_pages::tlog;
use mcs_platform::settings::Key;
use mcs_platform::{Ask, FileDialog};
use mcs_setup::setup::logs::LAST_DIR;
use mcs_ui::toast;

/// The app's settings, by its keys.
pub const RECENT: Key<Vec<String>> = Key::new("logReview.recent", Vec::new);
/// The mission on a graph.
const MISSION: Key<bool> = Key::new("logReview.mission", || true);
/// The vehicle's messages on a graph, and which.
const MESSAGES: Key<bool> = Key::new("logReview.messages", || true);
const GRAPH_LEVELS: Key<Levels> = Key::new("logReview.graphLevels", Levels::default);
/// Those a list shows.
pub const LEVELS: Key<Levels> = Key::new("logReview.levels", Levels::default);

const RECENT_MOST: usize = 8;
/// Line colors there are.
const COLORS: usize = 8;
/// The shortest stretch the graph zooms to (s).
pub const MIN_SPAN: f64 = 0.01;
/// How long a selection must stay put before it is summed up: not on every move of a drag.
const STATS_WAIT: Duration = Duration::from_millis(150);

/// Which messages are shown: each list, graph and map has its own choice.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Levels {
    pub error: bool,
    pub warn: bool,
    pub info: bool,
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            error: true,
            warn: true,
            info: true,
        }
    }
}

impl Levels {
    pub fn of(&mut self, l: Level) -> &mut bool {
        match l {
            Level::Error => &mut self.error,
            Level::Warn => &mut self.warn,
            Level::Info => &mut self.info,
        }
    }

    pub fn has(self, l: Level) -> bool {
        match l {
            Level::Error => self.error,
            Level::Warn => self.warn,
            Level::Info => self.info,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Error,
    Warn,
    Info,
}

impl Level {
    pub const ALL: [Self; 3] = [Self::Error, Self::Warn, Self::Info];

    pub fn name(self) -> &'static str {
        match self {
            Self::Error => tr!("message level" => "Error"),
            Self::Warn => tr!("message level" => "Warning"),
            Self::Info => tr!("message level" => "Info"),
        }
    }
}

/// Emergency to error, warning, the rest. Unknown (a .bin's texts, without a .tlog linked) counts
/// as info.
pub fn level_of(severity: Option<u8>) -> Level {
    match severity {
        Some(0..=3) => Level::Error,
        Some(4) => Level::Warn,
        _ => Level::Info,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Left,
    Right,
}

/// A field on the graph.
pub struct Plotted {
    /// "GPS[1].Alt"
    pub id: String,
    pub axis: Axis,
    /// Index into `theme`'s line colors; kept while it is plotted.
    pub color: usize,
    /// None: being read.
    pub data: Option<Arc<Series>>,
}

/// A stretch of the log, seconds from its start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub from: f64,
    pub to: f64,
}

impl Span {
    pub fn len(self) -> f64 {
        self.to - self.from
    }

    pub fn has(self, t: f64) -> bool {
        (self.from..=self.to).contains(&t)
    }
}

pub struct Doc {
    pub log: Arc<OpenLog>,
    pub summary: Summary,
}

/// The .tlog linked to a .bin for its texts' severities (a .bin records none for them).
#[derive(Default)]
pub struct Link {
    /// The one linked, with how many texts were found in it, of how many without a severity.
    pub linked: Option<(PathBuf, usize, usize)>,
    pub busy: bool,
    pub error: Option<String>,
    /// .tlogs recorded while the .bin was logging, the likeliest first; None: still looking.
    pub found: Option<Vec<TlogMatch>>,
    original: Option<Vec<ReviewText>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bookmark {
    /// Numbered in the order added.
    pub n: u32,
    pub time: f64,
}

/// Documentation may be fetched, not by tests.
const ONLINE: bool = !cfg!(test);

type Done = Box<dyn FnOnce(&mut Review) + Send>;

/// The selection summed up, per plotted field.
struct Stats {
    of: Span,
    ids: Vec<String>,
    fits: Vec<ReviewFit>,
}

/// What one Log Graph shows of the log.
pub struct Graph {
    id: CopyId,
    pub plotted: Vec<Plotted>,
    pub view: Span,
    selection: Option<Span>,
    selected_at: Instant,
    stats: Option<Stats>,
    summing: bool,
    /// The lines fitted to the selection are drawn.
    pub fitted: bool,
    /// The moment playing at the last look, if it was in view then.
    head_in_view: Option<f64>,
}

pub struct Review {
    pub doc: Option<Doc>,
    /// Goes up with each log opened or closed: what was asked about the one before is dropped.
    pub doc_id: u64,
    pub opening: Option<PathBuf>,
    pub error: Option<String>,
    /// Of each Log Graph open; not the one being drawn (`with_graph`).
    graphs: BTreeMap<CopyId, Graph>,
    /// The moment pointed at, in any panel; else the one clicked last.
    pub cursor: Option<f64>,
    kept: Option<f64>,
    /// Pointed at in this frame.
    pointed: Option<f64>,
    pub link: Link,
    /// The log's parameters' documentation.
    pub docs: Option<MetaSet>,
    /// What a .bin's messages and fields are.
    pub field_docs: Option<LogDocs>,
    /// Per log, by `key_of` its path.
    bookmarks: HashMap<String, Vec<Bookmark>>,
    player: Option<Arc<Player>>,
    pub playback: Option<PlaybackStatus>,
    pub hub: Arc<Hub>,
    inbox: Inbox,
    pub ctx: egui::Context,
    done: (Sender<Done>, Receiver<Done>),
    asked: u64,
}

/// Windows paths match whatever their case.
fn key_of(path: &str) -> String {
    if cfg!(windows) { path.to_lowercase() } else { path.into() }
}

pub fn same_path(a: &str, b: &str) -> bool {
    key_of(a) == key_of(b)
}

impl Review {
    pub fn new(hub: Arc<Hub>, inbox: Inbox, ctx: &egui::Context) -> Self {
        Self {
            doc: None,
            doc_id: 0,
            opening: None,
            error: None,
            graphs: BTreeMap::new(),
            cursor: None,
            kept: None,
            pointed: None,
            link: Link::default(),
            docs: None,
            field_docs: None,
            bookmarks: HashMap::new(),
            player: None,
            playback: None,
            hub,
            inbox,
            ctx: ctx.clone(),
            done: channel(),
            asked: 0,
        }
    }

    /// Do `work` on a thread; what it returns is done to this when the next frame begins.
    pub fn away<D>(&self, name: &str, work: impl FnOnce() -> D + Send + 'static)
    where
        D: FnOnce(&mut Self) + Send + 'static,
    {
        self.away_asking(Ask::Nothing, name, |_| work());
    }

    /// The same with the file the user picks first.
    fn away_asking<D>(&self, ask: Ask, name: &str, work: impl FnOnce(Option<PathBuf>) -> D + Send + 'static)
    where
        D: FnOnce(&mut Self) + Send + 'static,
    {
        let (tx, ctx) = (self.done.0.clone(), self.ctx.clone());
        let spawned = ask.then(name, move |path| {
            let done = work(path);
            let _ = tx.send(Box::new(done));
            ctx.request_repaint();
        });
        if let Err(e) = spawned {
            log::warn!("no thread for {name}: {e}");
        }
    }

    /// As `away`, about the log open now: dropped if another is by then.
    fn away_for_doc<D>(&self, name: &str, work: impl FnOnce(&OpenLog) -> D + Send + 'static)
    where
        D: FnOnce(&mut Self) + Send + 'static,
    {
        let Some(log) = self.doc.as_ref().map(|d| d.log.clone()) else { return };
        let id = self.doc_id;
        self.away(name, move || {
            let done = work(&log);
            move |me: &mut Self| {
                if me.doc_id == id {
                    done(me);
                }
            }
        });
    }

    /// At the start of every frame.
    pub fn poll(&mut self) {
        while let Ok(done) = self.done.1.try_recv() {
            done(self);
        }
        self.cursor = self.pointed.take().or(self.kept);
        self.player = self.hub.playback();
        self.playback = self.player.as_ref().map(|p| p.status());
        let open = self.path().map(key_of);
        let playing = self.playback.as_ref().map(|p| key_of(&p.path));
        // A log's bookmarks go when it is neither open here nor playing.
        self.bookmarks.retain(|k, _| Some(k) == open.as_ref() || Some(k) == playing.as_ref());
        let mut graphs = std::mem::take(&mut self.graphs);
        for g in graphs.values_mut() {
            g.follow_playhead(self);
            g.sum_selection(self);
        }
        self.graphs = graphs;
    }

    /// At the end of every frame.
    pub fn settle(&self) {
        // Nothing is pointed at any more: once again, without it.
        if self.pointed.is_none() && self.cursor != self.kept {
            self.ctx.request_repaint();
        }
        if self.playhead().is_some() && self.playback.as_ref().is_some_and(|p| p.playing) {
            self.ctx.request_repaint_after(Duration::from_millis(33));
        }
    }

    // ---------------------------------------------------------------- the log

    pub fn summary(&self) -> Option<&Summary> {
        self.doc.as_ref().map(|d| &d.summary)
    }

    pub fn path(&self) -> Option<&str> {
        self.summary().map(|s| s.path.as_str())
    }

    /// Open a log; what was plotted stays plotted where the new log has it. Until it is open the
    /// log before stays (one that can't be read changes nothing).
    pub fn open(&mut self, path: &Path) {
        self.asked += 1;
        let me = self.asked;
        self.opening = Some(path.into());
        self.error = None;
        let path = path.to_path_buf();
        self.away("open-log", move || {
            mcs_ui::i18n::remember_english();
            let read = std::panic::catch_unwind(|| {
                let log = open_log::open(&path)?;
                let summary = summary::summarize(&log);
                Ok::<_, String>(Doc { log, summary })
            });
            let read = read.unwrap_or_else(|_| Err(tr!("{path}: the log could not be read", path = path.display())));
            let read = read.map_err(|e| (mcs_ui::i18n::english(&e), e));
            move |r: &mut Self| {
                if r.asked != me {
                    return;
                }
                r.opening = None;
                r.remember(&path.display().to_string(), read.is_ok());
                match read {
                    Ok(doc) => r.opened(doc),
                    Err((english, e)) => {
                        log::warn!("log not opened: {english}");
                        r.error = Some(e);
                    }
                }
            }
        });
    }

    /// Open a log here, and paused in Log Playback as well (never instead of a vehicle).
    pub fn open_for_both(&mut self, path: &Path) {
        self.open(path);
        let (hub, inbox, path) = (self.hub.clone(), self.inbox.clone(), path.to_path_buf());
        if self.playback.as_ref().is_some_and(|p| same_path(&p.path, &path.display().to_string())) {
            return;
        }
        self.away("load-log", move || {
            let link = hub.link_status();
            if (!link.connected || link.playback)
                && let Err(e) = hub.play_log(&path, 0.0, false)
            {
                inbox.say(3, format!("Could not load {} for playback: {e}", file_name(&path)));
            }
            |_: &mut Self| {}
        });
    }

    /// Open in Log Playback: play it, and open it here.
    pub fn play_and_open(&mut self, path: &Path) {
        let link = self.hub.link_status();
        if link.connected && !link.playback {
            self.open_for_both(path);
        } else {
            self.open(path);
            self.play_from(path.display().to_string(), 0.0);
        }
    }

    fn remember(&self, path: &str, ok: bool) {
        let mut all = RECENT.get();
        all.retain(|p| p != path);
        if ok {
            all.insert(0, path.into());
            all.truncate(RECENT_MOST);
        }
        RECENT.set(&all);
    }

    pub fn forget_recent(&self, path: &str) {
        self.remember(path, false);
    }

    fn reset(&mut self) {
        self.doc_id += 1;
        for g in self.graphs.values_mut() {
            (g.selection, g.stats, g.summing, g.fitted) = (None, None, false, false);
            g.plotted.iter_mut().for_each(|p| p.data = None);
        }
        (self.cursor, self.kept, self.pointed) = (None, None, None);
        (self.docs, self.field_docs) = (None, None);
        self.link = Link::default();
    }

    fn opened(&mut self, doc: Doc) {
        self.reset();
        let (format, firmware) = (doc.summary.format, doc.summary.firmware);
        let version = doc.summary.version.clone();
        let params = !doc.summary.params.is_empty();
        self.doc = Some(doc);
        let mut graphs = std::mem::take(&mut self.graphs);
        for g in graphs.values_mut() {
            g.view = self.whole();
            g.plotted.retain(|p| self.has_field(&p.id));
            g.plotted.iter().for_each(|p| g.read_field(self, &p.id));
        }
        self.graphs = graphs;
        if format == LogFormat::Bin {
            self.away_for_doc("log-docs", move |log| {
                let docs = log_meta::load(firmware, &mcs_pages::params::docs::folder(), ONLINE);
                let docs = docs.ok().filter(|_| matches!(log.source(), LogSource::Bin(_)));
                move |r: &mut Self| r.field_docs = docs
            });
            let dirs = self.log_dirs();
            self.away_for_doc("find-tlogs", move |log| {
                let found = match log.source() {
                    LogSource::Bin(bin) => bin.start_utc_ms().map(|t| summary::find_tlogs(&dirs, t, t + bin.duration() * 1000.0)),
                    _ => None,
                };
                move |r: &mut Self| r.link.found = Some(found.unwrap_or_default())
            });
        }
        if params && firmware != Firmware::Unknown {
            self.away_for_doc("log-param-docs", move |_| {
                let docs = param_meta::load(firmware, version.as_ref(), &mcs_pages::params::docs::folder(), ONLINE).ok();
                move |r: &mut Self| r.docs = docs
            });
        }
    }

    /// Where telemetry logs are looked for.
    fn log_dirs(&self) -> Vec<PathBuf> {
        let beside = self.path().and_then(|p| Path::new(p).parent()).map(Path::to_path_buf);
        let mut dirs: Vec<_> = self.hub.log_dir().into_iter().chain([tlog::default_dir().into()]).chain(beside).collect();
        dirs.dedup();
        dirs
    }

    pub fn close(&mut self) {
        self.asked += 1;
        (self.opening, self.error) = (None, None);
        self.reset();
        self.doc = None;
    }

    /// Ask for a log and open it: paused in Log Playback too, or playing at once.
    pub fn pick(&mut self, play: bool) {
        let dir = Some(LAST_DIR.get()).filter(|d| !d.is_empty()).map(PathBuf::from);
        let dir = dir.unwrap_or_else(tlog::folder);
        let dialog = FileDialog::new()
            .set_title(unmarked(tr!("Open a flight log")))
            .set_directory(dir)
            .add_filter(unmarked(tr!("Flight logs (.bin, .ulg, .tlog)")), &["bin", "ulg", "tlog"])
            .add_filter(unmarked(tr!("DataFlash logs (.bin)")), &["bin"])
            .add_filter(unmarked(tr!("PX4 logs (.ulg)")), &["ulg"])
            .add_filter(unmarked(tr!("Telemetry logs (.tlog)")), &["tlog"])
            .add_filter(unmarked(tr!("All files")), &["*"]);
        self.away_asking(dialog.open(), "pick-log", move |picked| {
            move |r: &mut Self| {
                let Some(path) = picked else { return };
                if let Some(dir) = path.parent() {
                    LAST_DIR.set(&dir.display().to_string());
                }
                if play { r.play_and_open(&path) } else { r.open_for_both(&path) }
            }
        });
    }

    // ---------------------------------------------------------------- the .tlog linked

    pub fn link_tlog(&mut self, path: &Path) {
        (self.link.busy, self.link.error) = (true, None);
        let path = path.to_path_buf();
        self.away_for_doc("link-tlog", move |log| {
            let read = summary::link(log, &path);
            move |r: &mut Self| {
                r.link.busy = false;
                match (read, &mut r.doc) {
                    (Ok(l), Some(doc)) => {
                        let before = std::mem::replace(&mut doc.summary.texts, l.texts);
                        r.link.original.get_or_insert(before);
                        r.link.linked = Some((path, l.matched, l.total));
                    }
                    (Err(e), _) => r.link.error = Some(e),
                    _ => {}
                }
            }
        });
    }

    pub fn pick_and_link(&mut self) {
        let found = self
            .link
            .found
            .as_ref()
            .and_then(|f| Path::new(&f.first()?.path).parent().map(Path::to_path_buf));
        let dir = found.unwrap_or_else(tlog::folder);
        let id = self.doc_id;
        let dialog = FileDialog::new()
            .set_title(unmarked(tr!("Link the telemetry log (.tlog) of the same flight")))
            .set_directory(dir)
            .add_filter(unmarked(tr!("Telemetry logs (.tlog)")), &["tlog"]);
        self.away_asking(dialog.open(), "pick-tlog", move |picked| {
            move |r: &mut Self| {
                if let Some(path) = picked.filter(|_| r.doc_id == id) {
                    r.link_tlog(&path);
                }
            }
        });
    }

    /// Back to the .bin's own severities.
    pub fn unlink_tlog(&mut self) {
        if let (Some(texts), Some(doc)) = (self.link.original.take(), &mut self.doc) {
            doc.summary.texts = texts;
        }
        (self.link.linked, self.link.error) = (None, None);
    }

    // ---------------------------------------------------------------- what is plotted

    /// Do something with a Log Graph's own; one not seen before shows the whole log.
    pub fn with_graph<D>(&mut self, id: &CopyId, work: impl FnOnce(&mut Self, &mut Graph) -> D) -> D {
        let mut g = self.graphs.remove(id).unwrap_or_else(|| Graph::new(id.clone(), self.whole()));
        let done = work(self, &mut g);
        self.graphs.insert(id.clone(), g);
        done
    }

    /// Those of the Log Graphs closed go.
    pub fn keep_graphs(&mut self, is_open: impl Fn(Screen, &str) -> bool) {
        self.graphs.retain(|(screen, copy), _| is_open(*screen, copy));
    }

    fn has_field(&self, id: &str) -> bool {
        let Some((message, field)) = id.rsplit_once('.') else { return false };
        let m = self.summary().and_then(|s| s.messages.iter().find(|m| m.name == message));
        m.is_some_and(|m| m.fields.iter().any(|f| f.name == field))
    }

    /// The unit of a field, as the log gives it.
    pub fn unit_of(&self, id: &str) -> Option<&str> {
        let (message, field) = id.rsplit_once('.')?;
        let m = self.summary()?.messages.iter().find(|m| m.name == message)?;
        m.fields.iter().find(|f| f.name == field)?.unit.as_deref()
    }

    fn duration(&self) -> f64 {
        self.summary().map_or(1.0, |s| s.duration).max(MIN_SPAN)
    }

    fn whole(&self) -> Span {
        Span {
            from: 0.0,
            to: self.duration(),
        }
    }

    // ---------------------------------------------------------------- the moment

    /// Show `t` on every graph (moved there if it is outside the stretch shown); kept there when
    /// the pointer moves off.
    pub fn show_moment(&mut self, t: f64) {
        let mut graphs = std::mem::take(&mut self.graphs);
        graphs.values_mut().for_each(|g| g.reveal(self, t));
        self.graphs = graphs;
        self.kept = Some(t);
        self.point_at(t);
    }

    /// The pointer is on something of that moment: every panel shows it. Call it each frame.
    pub fn point_at(&mut self, t: f64) {
        self.pointed = Some(t);
        if self.cursor != Some(t) {
            self.cursor = Some(t);
            // The panels drawn before this one.
            self.ctx.request_repaint();
        }
    }

    pub fn kept_moment(&self) -> Option<f64> {
        self.kept
    }

    pub fn mode_at(&self, t: f64) -> Option<&str> {
        let modes = &self.summary()?.modes;
        let i = modes.partition_point(|m| m.time <= t);
        Some(&modes.get(i.checked_sub(1)?)?.name)
    }

    /// The text nearest a moment, of these levels.
    pub fn text_near(&self, t: f64, within: f64, levels: Levels) -> Option<&ReviewText> {
        let all = self.summary()?.texts.iter().filter(|x| levels.has(level_of(x.severity)));
        nearest(all, t, within, |x| x.time)
    }

    /// The mission item that started or was reached nearest a moment.
    pub fn event_near(&self, t: f64, within: f64) -> Option<&ReviewMissionEvent> {
        nearest(self.summary()?.mission_events.iter(), t, within, |e| e.time)
    }

    // ---------------------------------------------------------------- playback and bookmarks

    /// The player, when it has the log open here.
    fn player_here(&self) -> Option<&Arc<Player>> {
        let (here, playing) = (self.path()?, self.playback.as_ref()?);
        self.player.as_ref().filter(|_| same_path(here, &playing.path))
    }

    pub fn player(&self) -> Option<&Arc<Player>> {
        self.player.as_ref()
    }

    /// The moment playing, when the log open here plays.
    pub fn playhead(&self) -> Option<f64> {
        self.player_here().and(self.playback.as_ref()).map(|p| p.position)
    }

    /// Move the player to a moment when it has this log. False: it doesn't.
    pub fn seek_here(&self, t: f64) -> bool {
        let Some(p) = self.player_here() else { return false };
        p.seek(t);
        self.ctx.request_repaint();
        true
    }

    /// Play the log at `path` from a moment: the player moves there if it has it, else it is
    /// loaded (never instead of a vehicle).
    pub fn play_from(&self, path: String, t: f64) {
        if let (Some(p), Some(s)) = (&self.player, &self.playback)
            && same_path(&s.path, &path)
        {
            p.seek(t);
            p.set_playing(true);
            return;
        }
        let (hub, ctx) = (self.hub.clone(), self.ctx.clone());
        self.away("play-log", move || {
            if let Err(e) = hub.play_log(Path::new(&path), t.max(0.0), true) {
                toast::bad(&ctx, tr!("Could not play {name}: {error}", name = file_name(Path::new(&path)), error = e));
            }
            |_: &mut Self| {}
        });
    }

    pub fn play_here(&mut self, t: f64) {
        self.show_moment(t);
        if let Some(path) = self.path().map(str::to_string) {
            self.play_from(path, t);
        }
    }

    pub fn bookmarks_of(&self, path: &str) -> &[Bookmark] {
        self.bookmarks.get(&key_of(path)).map_or(&[], Vec::as_slice)
    }

    /// Of the log open here.
    pub fn bookmarks(&self) -> &[Bookmark] {
        self.path().map_or(&[], |p| self.bookmarks_of(p))
    }

    /// Mark a moment of a log (once per moment).
    pub fn add_bookmark(&mut self, path: &str, time: f64) {
        let list = self.bookmarks.entry(key_of(path)).or_default();
        if !time.is_finite() || list.iter().any(|b| (b.time - time).abs() < 0.05) {
            return;
        }
        let n = list.iter().map(|b| b.n).max().unwrap_or(0) + 1;
        list.push(Bookmark { n, time });
        list.sort_by(|a, b| a.time.total_cmp(&b.time));
    }

    pub fn bookmark_here(&mut self, t: f64) {
        if let Some(path) = self.path().map(str::to_string) {
            self.add_bookmark(&path, t);
        }
    }

    pub fn remove_bookmark(&mut self, path: &str, n: u32) {
        if let Some(list) = self.bookmarks.get_mut(&key_of(path)) {
            list.retain(|b| b.n != n);
        }
    }
}

impl Graph {
    fn new(id: CopyId, view: Span) -> Self {
        Self {
            id,
            plotted: Vec::new(),
            view,
            selection: None,
            selected_at: Instant::now(),
            stats: None,
            summing: false,
            fitted: false,
            head_in_view: None,
        }
    }

    /// Whether it shows the mission.
    pub fn mission(&self) -> Key<bool> {
        MISSION.at(&self.id.1)
    }

    /// Whether it shows the vehicle's messages, and which.
    pub fn messages(&self) -> Key<bool> {
        MESSAGES.at(&self.id.1)
    }

    pub fn levels(&self) -> Key<Levels> {
        GRAPH_LEVELS.at(&self.id.1)
    }

    fn read_field(&self, r: &Review, id: &str) {
        let (me, id) = (self.id.clone(), id.to_string());
        r.away_for_doc("log-field", move |log| {
            let data = log.values(&id).map(|v| Arc::new(Series::new(v)));
            move |r: &mut Review| {
                let Some(g) = r.graphs.get_mut(&me) else { return };
                let Some(data) = data else {
                    g.remove_plot(&id);
                    return;
                };
                if let Some(p) = g.plotted.iter_mut().find(|p| p.id == id) {
                    p.data = Some(data);
                }
            }
        });
    }

    /// Click on a field: on `axis` if it isn't, off if it already is there.
    pub fn toggle_plot(&mut self, r: &Review, id: &str, axis: Axis) {
        self.fitted = false;
        if let Some(i) = self.plotted.iter().position(|p| p.id == id) {
            match self.plotted.get_mut(i) {
                Some(p) if p.axis != axis => p.axis = axis,
                _ => _ = self.plotted.remove(i),
            }
            return;
        }
        let used = |c: &usize| self.plotted.iter().any(|p| p.color == *c);
        let color = (0..COLORS).find(|c| !used(c)).unwrap_or(self.plotted.len() % COLORS);
        self.plotted.push(Plotted {
            id: id.into(),
            axis,
            color,
            data: None,
        });
        self.read_field(r, id);
    }

    pub fn remove_plot(&mut self, id: &str) {
        self.plotted.retain(|p| p.id != id);
    }

    /// Show a stretch, kept inside the log and at least `MIN_SPAN` long.
    pub fn show_span(&mut self, r: &Review, s: Span) {
        let d = r.duration();
        let width = if s.len().is_finite() { s.len().clamp(MIN_SPAN, d) } else { d };
        let from = s.from.clamp(0.0, d - width);
        self.view = Span { from, to: from + width };
        // Moved by the user: the moment playing is followed again only if it is still in view.
        self.head_in_view = r.playhead().filter(|t| self.view.has(*t));
    }

    /// Zoom by `factor` (> 1: out) keeping the moment `at` where it is.
    pub fn zoom_at(&mut self, r: &Review, at: f64, factor: f64) {
        let Span { from, to } = self.view;
        self.show_span(
            r,
            Span {
                from: at - (at - from) * factor,
                to: at + (to - at) * factor,
            },
        );
    }

    pub fn pan_by(&mut self, r: &Review, seconds: f64) {
        let Span { from, to } = self.view;
        self.show_span(
            r,
            Span {
                from: from + seconds,
                to: to + seconds,
            },
        );
    }

    pub fn show_all(&mut self, r: &Review) {
        self.show_span(r, r.whole());
    }

    /// Move to a moment out of view.
    pub fn reveal(&mut self, r: &Review, t: f64) {
        if !self.view.has(t) {
            let half = self.view.len() / 2.0;
            self.show_span(r, Span { from: t - half, to: t + half });
        }
    }

    pub fn selection(&self) -> Option<Span> {
        self.selection
    }

    pub fn select(&mut self, s: Option<Span>) {
        if s != self.selection {
            (self.selection, self.selected_at, self.fitted) = (s, Instant::now(), false);
        }
    }

    /// Each plotted field summed up over the selection (every sample), in their order; None: no
    /// selection, or not known yet.
    pub fn stats(&self) -> Option<&[ReviewFit]> {
        let s = self.stats.as_ref()?;
        let same = Some(s.of) == self.selection && s.ids.iter().eq(self.plotted.iter().map(|p| &p.id));
        same.then_some(&s.fits)
    }

    fn sum_selection(&mut self, r: &Review) {
        let Some(of) = self.selection.filter(|_| !self.plotted.is_empty() && !self.summing && self.stats().is_none()) else {
            return;
        };
        let left = STATS_WAIT.saturating_sub(self.selected_at.elapsed());
        if !left.is_zero() {
            r.ctx.request_repaint_after(left);
            return;
        }
        let of_all: Option<Vec<_>> = self.plotted.iter().map(|p| Some((p.id.clone(), p.data.clone()?))).collect();
        let Some(fields) = of_all else { return };
        self.summing = true;
        let me = self.id.clone();
        r.away_for_doc("log-stats", move |_| {
            let fits = fields.iter().map(|(id, s)| crate_series::fit(id, &s.values, of.from, of.to)).collect();
            move |r: &mut Review| {
                let Some(g) = r.graphs.get_mut(&me) else { return };
                g.summing = false;
                let ids = fields.into_iter().map(|f| f.0).collect();
                g.stats = Some(Stats { of, ids, fits });
            }
        });
    }

    /// While it plays the graph keeps the moment playing in view: when it runs off the right, the
    /// next stretch is shown, starting a little before it. Not when the user had moved the graph
    /// away from it, nor after a jump back.
    fn follow_playhead(&mut self, r: &Review) {
        let was = self.head_in_view;
        let head = r.playhead();
        self.head_in_view = head.filter(|t| self.view.has(*t));
        let playing = r.playback.as_ref().is_some_and(|p| p.playing);
        if let (Some(t), Some(was), None, true) = (head, was, self.head_in_view, playing)
            && t >= was
        {
            let span = self.view.len();
            self.show_span(
                r,
                Span {
                    from: t - span * 0.05,
                    to: t + span * 0.95,
                },
            );
        }
    }
}

fn nearest<'a, T>(all: impl Iterator<Item = &'a T>, t: f64, within: f64, time: impl Fn(&T) -> f64) -> Option<&'a T> {
    let away = |x: &T| (time(x) - t).abs();
    all.filter(|x| away(x) <= within).min_by(|a, b| away(a).total_cmp(&away(b)))
}

/// "WP 3 WAYPOINT": a mission item as the graph and map name it.
pub fn item_label(seq: u32, name: &str) -> String {
    if name.is_empty() {
        tr!("WP {seq}", seq)
    } else {
        tr!("WP {seq} {name}", seq, name)
    }
}

/// A .tlog and a .ulg report items reached, a .bin items started.
pub fn event_text(e: &ReviewMissionEvent) -> String {
    let item = item_label(e.seq, &e.name);
    if e.reached {
        tr!("{item} reached", item)
    } else {
        tr!("{item} started", item)
    }
}

/// "1:05.3", "1:02:03" (from the start of the log).
pub fn fmt_time(s: f64, places: usize) -> String {
    // Rounded first, so 59.96 s is 1:00.0, not 0:60.0.
    let scale = 10f64.powi(places as i32);
    let r = (s.abs() * scale).round() / scale;
    let neg = if s < 0.0 && r > 0.0 { "−" } else { "" };
    let (h, m) = ((r / 3600.0).floor(), ((r % 3600.0) / 60.0).floor());
    let width = if places > 0 { places + 3 } else { 2 };
    let sec = format!("{:0width$.places$}", r % 60.0);
    if h > 0.0 {
        format!("{neg}{h}:{m:02}:{sec}")
    } else {
        format!("{neg}{m}:{sec}")
    }
}

/// A value as the graph's readouts show it: 6 significant digits.
pub fn fmt_value(v: Option<f64>) -> String {
    let Some(v) = v.filter(|v| v.is_finite()) else { return "–".into() };
    let a = v.abs();
    if a != 0.0 && !(1e-4..1e7).contains(&a) {
        let s = format!("{v:.3e}");
        return if s.contains("e-") { s } else { s.replace('e', "e+") };
    }
    let before = if a < 1.0 {
        a.max(1e-300).log10().floor() as i32 + 1
    } else {
        a.log10() as i32 + 1
    };
    let rounded = format!("{v:.*}", (6 - before).max(0) as usize);
    let short = if rounded.contains('.') {
        rounded.trim_end_matches('0').trim_end_matches('.')
    } else {
        &rounded
    };
    if short == "-0" { "0".into() } else { short.into() }
}

/// A whole number with thousands separated.
pub fn count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "1,234 messages".
pub fn message_count(n: u64) -> String {
    tr!("{n} message" | "{n} messages" % n).replacen(&n.to_string(), &count(n), 1)
}

/// Around what is bold in a text.
const BOLD: char = '\u{1}';

/// For a value of a text shown in parts.
pub fn bold(s: &str) -> String {
    format!("{BOLD}{s}{BOLD}")
}

/// The parts of such a text, and which are bold.
pub fn parts(text: &str) -> impl Iterator<Item = (&str, bool)> {
    text.split(BOLD).enumerate().map(|(i, s)| (s, i % 2 == 1)).filter(|p| !p.0.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_values_as_the_app_writes_them() {
        assert_eq!(fmt_time(65.34, 1), "1:05.3");
        assert_eq!(fmt_time(59.96, 1), "1:00.0");
        assert_eq!(fmt_time(3723.0, 0), "1:02:03");
        assert_eq!(fmt_time(3661.25, 2), "1:01:01.25");
        assert_eq!(fmt_time(-0.4, 0), "0:00");
        for (v, s) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (12.5, "12.5"),
            (-0.012345678, "-0.0123457"),
            (123456.789, "123457"),
            (1234567.0, "1234567"),
            (-35.363261, "-35.3633"),
            (12345678.0, "1.235e+7"),
            (0.00001234, "1.234e-5"),
        ] {
            assert_eq!(fmt_value(Some(v)), s);
        }
        assert_eq!((fmt_value(None), fmt_value(Some(f64::NAN))), ("–".into(), "–".into()));
        assert_eq!((count(7), count(1234), count(1234567)), ("7".into(), "1,234".into(), "1,234,567".into()));
    }

    fn wait(r: &mut Review, until: impl Fn(&Review) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !until(r) {
            assert!(Instant::now() < end, "took too long");
            r.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn first() -> CopyId {
        (Screen::Review, String::new())
    }

    fn graph(r: &Review) -> &Graph {
        r.graphs.get(&first()).unwrap()
    }

    fn change(r: &mut Review, work: impl FnOnce(&mut Graph, &Review)) {
        r.with_graph(&first(), |r, g| work(g, r));
    }

    /// The graph as the playback's timeline: it pages along, but not after the user moved away.
    #[test]
    fn follows_the_log_playing() {
        let dir = std::env::temp_dir().join(format!("mcs-native-follow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("one.bin");
        std::fs::write(&file, crate::synth::log(60.0, 10)).unwrap();
        let mut r = Review::new(Arc::new(Hub::new(|_| {})), Inbox::default(), &egui::Context::default());
        assert!(!r.seek_here(3.0), "nothing plays");
        r.open_for_both(&file);
        wait(&mut r, |r| r.doc.is_some() && r.playhead().is_some());
        let paused = |r: &mut Review, t: f64| {
            assert!(r.seek_here(t));
            wait(r, |r| r.playhead().is_some_and(|p| (p - t).abs() < 0.5));
        };
        let near = |r: &Review, from: f64, to: f64| (graph(r).view.from - from).abs() < 0.2 && (graph(r).view.to - to).abs() < 0.2;
        change(&mut r, |g, r| g.show_span(r, Span { from: 0.0, to: 10.0 }));
        paused(&mut r, 9.6);
        assert!(near(&r, 0.0, 10.0));
        // Off the right edge: the next stretch, from a little before it.
        r.play_here(9.6);
        wait(&mut r, |r| graph(r).view.from > 5.0);
        assert!(near(&r, 9.5, 19.5), "{:?}", graph(&r).view);
        // Moved away by hand: left alone.
        change(&mut r, |g, r| g.show_span(r, Span { from: 40.0, to: 50.0 }));
        let at = r.playhead().unwrap();
        wait(&mut r, |r| r.playhead().is_some_and(|p| p > at + 0.3));
        assert!(near(&r, 40.0, 50.0));
        // In view again, then a jump back out of it.
        change(&mut r, |g, r| g.show_span(r, Span { from: 5.0, to: 15.0 }));
        r.poll();
        assert!(r.seek_here(1.0));
        wait(&mut r, |r| r.playhead().is_some_and(|p| p < 3.0));
        assert!(near(&r, 5.0, 15.0));
        r.hub.disconnect();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_log_from_opening_to_closing() {
        let dir = std::env::temp_dir().join(format!("mcs-native-review-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("one.bin");
        std::fs::write(&file, crate::synth::log(20.0, 50)).unwrap();
        let mut r = Review::new(Arc::new(Hub::new(|_| {})), Inbox::default(), &egui::Context::default());
        r.open(&file);
        wait(&mut r, |r| r.doc.is_some());
        let s = r.summary().unwrap();
        assert!(
            (s.duration - 20.0).abs() < 0.1 && s.modes.len() == 3 && !s.paths.is_empty(),
            "{} {}",
            s.duration,
            s.modes.len()
        );
        change(&mut r, |g, r| g.toggle_plot(r, "ATT.Roll", Axis::Left));
        change(&mut r, |g, r| g.toggle_plot(r, "GPS[0].Alt", Axis::Right));
        wait(&mut r, |r| graph(r).plotted.iter().all(|p| p.data.is_some()));
        assert_eq!((graph(&r).plotted[0].color, graph(&r).plotted[1].color), (0, 1));

        change(&mut r, |g, r| g.zoom_at(r, 10.0, 0.5));
        assert!(
            (graph(&r).view.from - 5.0).abs() < 1e-9 && (graph(&r).view.to - 15.0).abs() < 0.02,
            "{:?}",
            graph(&r).view
        );
        change(&mut r, |g, r| g.pan_by(r, 100.0));
        assert!((graph(&r).view.to - r.duration()).abs() < 1e-9 && (graph(&r).view.len() - 10.0).abs() < 0.02);
        r.show_moment(1.0);
        assert!(graph(&r).view.has(1.0) && r.cursor == Some(1.0));
        r.point_at(2.0);
        r.poll();
        assert_eq!(r.cursor, Some(2.0), "pointed at in the last frame");
        r.poll();
        assert_eq!(r.cursor, Some(1.0), "back to the one clicked");

        change(&mut r, |g, _| g.select(Some(Span { from: 2.0, to: 4.0 })));
        assert!(graph(&r).stats().is_none());
        wait(&mut r, |r| graph(r).stats().is_some());
        assert!(graph(&r).stats().unwrap()[0].count >= 100);

        r.bookmark_here(3.0);
        r.bookmark_here(1.0);
        r.bookmark_here(3.01);
        assert_eq!(r.bookmarks(), [Bookmark { n: 2, time: 1.0 }, Bookmark { n: 1, time: 3.0 }]);
        r.poll();
        assert_eq!(r.bookmarks().len(), 2);

        // Not a log: the one open stays.
        r.open(&dir.join("none.ulg"));
        wait(&mut r, |r| r.opening.is_none());
        assert!(r.error.is_some() && r.doc.is_some());
        r.close();
        r.poll();
        assert!(r.doc.is_none() && r.bookmarks.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn two_graphs_keep_their_own_fields_and_stretch() {
        let mut r = super::super::testing::open_log("two-graphs", &egui::Context::default());
        let other = (Screen::Review, "2".to_string());
        change(&mut r, |g, r| g.toggle_plot(r, "ATT.Roll", Axis::Left));
        r.with_graph(&other, |r, g| g.toggle_plot(r, "ATT.Pitch", Axis::Right));
        change(&mut r, |g, r| g.show_span(r, Span { from: 2.0, to: 4.0 }));
        let ids = |r: &Review, id: &CopyId| r.graphs[id].plotted.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&r, &first()), ["ATT.Roll"]);
        assert_eq!(ids(&r, &other), ["ATT.Pitch"]);
        assert_eq!(r.graphs[&other].view, r.whole());
        // A moment picked anywhere comes into view on both.
        r.show_moment(6.0);
        assert!(r.graphs.values().all(|g| g.view.has(6.0)));
        r.keep_graphs(|_, copy| copy.is_empty());
        assert_eq!(r.graphs.len(), 1);
    }
}
