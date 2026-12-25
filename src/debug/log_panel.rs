//! The System Log panel (src/panels/debug/SystemLogPanel.tsx): what MCS logged, live.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, Rect, Ui, pos2, vec2};

use super::syslog::{self, KEEP, Level, Line};
use super::{LOG_LEVEL, Mono, toolbar};
use crate::draw::{at_end, empty, line, selectable, span, wrapped};
use crate::theme::{self, Theme};
use crate::toast;

const POLL: Duration = Duration::from_secs(1);
const SIZE: f32 = 12.0;
const LEVEL: f32 = 44.0;
const PAD: f32 = 8.0;
const GAP: f32 = 8.0;

#[derive(Default)]
pub struct LogPanel {
    lines: VecDeque<Arc<Line>>,
    polled: Option<Instant>,
    filter: String,
    /// "Clear" hides the lines up to this one; the log keeps them.
    cleared: u64,
    /// The lines that pass, as of these settings.
    shown: Vec<Arc<Line>>,
    shown_of: Option<(u64, u64, Level, String)>,
    layout: Layout,
    /// "Show file" didn't work.
    failed: Option<Receiver<String>>,
}

/// Where each shown line is. Only long lines are laid out for it, once per width.
#[derive(Default)]
struct Layout {
    /// Panel width, a character's width, of these lines' text.
    of: (f32, f32),
    heights: HashMap<u64, f32>,
    /// Each line's top, and the end of the last.
    tops: Vec<f32>,
}

fn level_name(l: Level) -> &'static str {
    match l {
        Level::Error => "Error",
        Level::Warn => "Warning",
        Level::Info => "Info",
        Level::Debug => "Debug",
        Level::Trace => "Trace",
    }
}

/// Local time with ms: 14:05:09.123
fn time_text(ms: u64) -> String {
    let t = mcs_util::local_time::from_unix_local(ms / 1000);
    format!("{:02}:{:02}:{:02}.{:03}", t.hour, t.minute, t.second, ms % 1000)
}

/// As copied.
fn line_text(l: &Line) -> String {
    format!("{} {:<5} {}: {}", time_text(l.time), l.level.tag(), l.target, l.text)
}

/// `filter`: in lower case.
fn passes(l: &Line, cleared: u64, least: Level, filter: &str) -> bool {
    l.seq > cleared && l.level <= least && (filter.is_empty() || format!("{} {}", l.target, l.text).to_lowercase().contains(filter))
}

fn copied(n: usize) -> String {
    format!("Copied {n} line{}", if n == 1 { "" } else { "s" })
}

impl LogPanel {
    pub fn ui(&mut self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        self.poll(ui.ctx());
        self.filter(LOG_LEVEL.get());
        self.toolbar(ui, t);
        // The toolbar may have changed what is shown.
        self.filter(LOG_LEVEL.get());
        if self.shown.is_empty() {
            let none = self.lines.is_empty();
            empty(ui, t, if none { "Nothing logged yet." } else { "No lines match." });
        } else {
            let mono = Mono::of(ui.ctx());
            let (shown, layout) = (&self.shown, &mut self.layout);
            // Follows the newest line until scrolled up.
            let list = egui::ScrollArea::vertical().id_salt("system log").auto_shrink(false).stick_to_bottom(true);
            list.show_viewport(ui, |ui, view| {
                let at = ui.max_rect().min + vec2(0.0, 2.0);
                let width = ui.max_rect().width();
                layout.update(ui, &mono, shown, width);
                let from = layout.tops.partition_point(|y| *y < view.top() - 2.0).saturating_sub(1);
                for (l, tops) in shown.iter().zip(layout.tops.windows(2)).skip(from) {
                    if tops[0] > view.bottom() {
                        break;
                    }
                    draw(ui, t, &mono, l, layout.of.1, span(at, width, tops[0], tops[1] - tops[0]));
                }
                ui.set_min_height(layout.tops.last().copied().unwrap_or(0.0) + 4.0);
            });
        }
        if let Some(e) = self.failed.as_ref().and_then(|f| f.try_recv().ok()) {
            self.failed = None;
            toast::bad(ui.ctx(), e);
        }
    }

    /// Once a second, only while the panel is drawn.
    fn poll(&mut self, ctx: &egui::Context) {
        if self.polled.is_none_or(|p| p.elapsed() >= POLL) {
            self.polled = Some(Instant::now());
            self.lines.extend(syslog::after(self.lines.back().map_or(0, |l| l.seq)));
            let over = self.lines.len().saturating_sub(KEEP);
            self.lines.drain(..over);
        }
        ctx.request_repaint_after(POLL.saturating_sub(self.polled.map_or(Duration::ZERO, |p| p.elapsed())));
    }

    fn filter(&mut self, least: Level) {
        let last = self.lines.back().map_or(0, |l| l.seq);
        let same = |of: &(u64, u64, Level, String)| (of.0, of.1, of.2) == (last, self.cleared, least) && of.3 == self.filter;
        if self.shown_of.as_ref().is_some_and(same) {
            return;
        }
        let f = self.filter.trim().to_lowercase();
        self.shown = self.lines.iter().filter(|l| passes(l, self.cleared, least, &f)).cloned().collect();
        self.shown_of = Some((last, self.cleared, least, self.filter.clone()));
        self.layout.tops.clear();
    }

    fn toolbar(&mut self, ui: &mut Ui, t: Theme) {
        toolbar(ui, t, |ui| {
            let mut level = LOG_LEVEL.get();
            let levels = egui::ComboBox::from_id_salt("level").selected_text(level_name(level)).width(84.0);
            let levels = levels.show_ui(ui, |ui| {
                for l in Level::ALL {
                    ui.selectable_value(&mut level, l, level_name(l));
                }
            });
            LOG_LEVEL.set(&level);
            levels.response.on_hover_text("Lowest level shown: it and everything more serious");
            let width = (ui.available_width() - 290.0).clamp(60.0, 160.0);
            ui.add_sized([width, 24.0], egui::TextEdit::singleline(&mut self.filter).hint_text("Filter…"));
            if ui.add_enabled(!self.shown.is_empty(), egui::Button::new("Copy")).clicked() {
                let text: Vec<String> = self.shown.iter().map(|l| line_text(l)).collect();
                ui.copy_text(text.join("\n"));
                toast::info(ui.ctx(), copied(text.len()));
            }
            let clear = ui.button("Clear").on_hover_text("Hide the lines shown now (they stay in the log file)");
            if clear.clicked() {
                self.cleared = self.lines.back().map_or(0, |l| l.seq);
            }
            if let Some(file) = syslog::file()
                && ui.button("Show file").on_hover_text(file.display().to_string()).clicked()
            {
                self.failed = Some(show_file(file, ui.ctx()));
            }
            at_end(ui, t, format!("{} / {}", self.shown.len(), self.lines.len()))
                .on_hover_text("Lines shown / kept (the last 2000; MCS_LOG=debug for more detail)");
        });
    }
}

/// Where a line's text starts and how wide it may be.
fn text_at(target: &str, width: f32, char_width: f32) -> (f32, f32) {
    let time = 12.0 * char_width;
    let x = PAD + time + GAP + LEVEL + GAP + target.chars().count() as f32 * char_width + GAP;
    (x, (width - x - PAD).max(5.0 * char_width))
}

impl Layout {
    fn update(&mut self, ui: &Ui, mono: &Mono, shown: &[Arc<Line>], width: f32) {
        let char_width = line(ui, "0000000000", mono.at(SIZE), Color32::WHITE, f32::INFINITY).size().x / 10.0;
        if self.of != (width, char_width) {
            self.of = (width, char_width);
            self.heights.clear();
            self.tops.clear();
        }
        if !self.tops.is_empty() {
            return;
        }
        // Those that have left the log.
        if self.heights.len() > 2 * KEEP {
            self.heights.clear();
        }
        let mut y = 0.0;
        self.tops.push(y);
        for l in shown {
            y += *self.heights.entry(l.seq).or_insert_with(|| {
                let (_, room) = text_at(&l.target, width, char_width);
                let short = l.text.bytes().all(|b| (b' '..=b'~').contains(&b)) && l.text.len() as f32 * char_width < room;
                let text = if short { "0" } else { &l.text };
                wrapped(ui, text, mono.at(SIZE), Color32::WHITE, room, Align::LEFT).size().y + 2.0
            });
            self.tops.push(y);
        }
    }
}

fn draw(ui: &Ui, t: Theme, mono: &Mono, l: &Line, char_width: f32, r: Rect) {
    if ui.rect_contains_pointer(r) {
        ui.painter().rect_filled(r, 0.0, t.hover());
    }
    let (level, color) = match l.level {
        Level::Error => (t.danger, t.danger),
        Level::Warn => (t.warn, t.warn),
        _ => (t.text_muted, t.text),
    };
    let id = ui.scope_id().with(l.seq);
    let put = |i: u8, x: f32, text: &str, font, color| {
        let g = line(ui, text, font, color, f32::INFINITY);
        selectable(ui, id.with(i), pos2(r.left() + x, r.top() + 1.0), g);
    };
    let level_x = PAD + 12.0 * char_width + GAP;
    put(0, PAD, &time_text(l.time), mono.at(SIZE), t.text_muted);
    put(1, level_x, l.level.tag(), mono.bold(SIZE), level);
    put(2, level_x + LEVEL + GAP, &l.target, mono.at(SIZE), t.text_muted);
    let (x, room) = text_at(&l.target, r.width(), char_width);
    let text = wrapped(ui, &l.text, mono.at(SIZE), color, room, Align::LEFT);
    selectable(ui, id.with(3), pos2(r.left() + x, r.top() + 1.0), text);
}

/// The file's folder in Explorer, with the file selected. The receiver hears if that failed.
fn show_file(file: &Path, ctx: &egui::Context) -> Receiver<String> {
    let (tx, rx) = channel();
    let (file, ctx) = (file.to_path_buf(), ctx.clone());
    let show = move || {
        if let Err(e) = reveal(&file) {
            log::warn!("the log's folder didn't open: {e}");
            let _ = tx.send("Could not open the folder".into());
            ctx.request_repaint();
        }
    };
    if let Err(e) = std::thread::Builder::new().name("show-file".into()).spawn(show) {
        log::error!("thread to show the log file not started: {e}");
    }
    rx
}

#[cfg(windows)]
pub(crate) fn reveal(file: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // Explorer opens some other folder when it can't find the file.
    std::fs::metadata(file)?;
    let file = std::path::absolute(file)?;
    // Its own quoting: "/select," stays outside. Its exit code says nothing.
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", file.display()))
        .status()
        .map(drop)
}

#[cfg(not(windows))]
pub(crate) fn reveal(file: &Path) -> std::io::Result<()> {
    let folder = file.parent().unwrap_or(Path::new("."));
    std::process::Command::new("xdg-open").arg(folder).status().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log_line(seq: u64, level: Level, text: &str) -> Arc<Line> {
        Arc::new(Line {
            seq,
            time: 1_796_310_309_007,
            level,
            target: "mcs_map::tiles".into(),
            text: text.into(),
        })
    }

    #[test]
    fn filters_by_level_text_and_clear() {
        let l = log_line(5, Level::Warn, "Tiles offline");
        assert!(passes(&l, 4, Level::Info, "") && passes(&l, 0, Level::Warn, ""));
        assert!(!passes(&l, 0, Level::Error, "") && !passes(&l, 5, Level::Info, ""));
        assert!(passes(&l, 0, Level::Info, "tiles offline") && passes(&l, 0, Level::Info, "mcs_map"));
        assert!(!passes(&l, 0, Level::Info, "terrain"));
    }

    #[test]
    fn copied_text() {
        let text = line_text(&log_line(1, Level::Info, "ready"));
        // The hour is the PC's.
        assert!(text.ends_with(":09.007 INFO  mcs_map::tiles: ready"), "{text}");
        assert_eq!((copied(1), copied(3)), ("Copied 1 line".into(), "Copied 3 lines".into()));
    }

    /// The heights guessed for short lines are what they get, and long ones wrap.
    #[test]
    fn lines_do_not_overlap() {
        let ctx = egui::Context::default();
        theme::set_fonts(&ctx);
        let mono = Mono {
            normal: egui::FontFamily::Monospace,
            bold: egui::FontFamily::Monospace,
        };
        let texts = [
            String::from("short"),
            "word ".repeat(80),
            "x".repeat(300),
            "two\nlines".into(),
            "é".into(),
            String::new(),
        ];
        let shown: Vec<_> = (1..).zip(&texts).map(|(i, s)| log_line(i, Level::Info, s)).collect();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut layout = Layout::default();
            layout.update(ui, &mono, &shown, 700.0);
            for (l, tops) in shown.iter().zip(layout.tops.windows(2)) {
                let room = text_at(&l.target, 700.0, layout.of.1).1;
                let real = wrapped(ui, &l.text, mono.at(SIZE), Color32::WHITE, room, Align::LEFT);
                assert_eq!(tops[1] - tops[0], real.size().y + 2.0, "{:?}", l.text);
            }
            let height = |i: usize| layout.tops[i + 1] - layout.tops[i];
            assert_eq!([height(0), height(3)], [18.0, 34.0]);
            assert!(height(1) > 60.0 && height(2) > 60.0);
        });
        out.textures_delta.clear();
    }
}
