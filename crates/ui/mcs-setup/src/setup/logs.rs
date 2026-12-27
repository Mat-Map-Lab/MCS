//! "Download via MAVLink…" (src/vehicle/VehicleLogsButton.tsx, vehicleLogs.ts): the button and its
//! window, the vehicle's onboard logs, the latest first. The button is on every log page and MAVFTP;
//! they share one list and one window. A download goes on with the window closed.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{
    self, Align, Align2, Color32, Context, FontId, Id, Layout, Margin, Rect, RichText, Sense, Shape, Stroke, Ui, ViewportCommand, ViewportId, pos2, vec2,
};
use mcs_util::local_time::from_unix_local;
use mcs_util::sync::lock;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::log_download::{LogDownload, VehicleLog};
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::tlog::free_path;

use super::files_save::{publish, reveal};
use super::files_work::file_name;
use super::kit::{self, Cx, Look, size};
use mcs_platform::settings::Key;
use mcs_ui::job::Job;
use mcs_ui::theme;
use mcs_ui::toast;

/// The folder of the last log opened or saved, REVIEW's too.
pub const LAST_DIR: Key<String> = Key::new("logReview.lastDir", String::new);

const LABEL: Msg = msg!("Download via MAVLink…");
const WIDTH: f32 = 620.0;
const ROW: f32 = 28.0;

#[derive(Debug, Clone)]
struct Transfer {
    id: u16,
    done: u64,
    total: u64,
    started: Instant,
    /// This log's number in the batch (from 1), and how many there are.
    index: usize,
    count: usize,
}

/// What the download's thread and the window share.
#[derive(Debug, Default)]
struct Shared {
    transfer: Option<Transfer>,
    /// Where each log downloaded from this list was saved.
    saved: BTreeMap<u16, PathBuf>,
}

#[derive(Debug, Default)]
struct Outcome {
    saved: Vec<PathBuf>,
    /// "Log 12: why"; a cancel isn't a failure.
    failed: Vec<String>,
}

/// What the buttons show, as of this frame.
#[derive(Clone, Default)]
struct State {
    blocked: Option<&'static str>,
    transfer: Option<Transfer>,
}

fn state_id() -> Id {
    Id::unique("vehicle logs state")
}

fn asked_id() -> Id {
    Id::unique("vehicle logs asked")
}

/// How wide the button is.
pub fn button_width(ui: &Ui) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(LABEL.tr().into(), font, Color32::WHITE).size().x;
    text.ceil() + 2.0 * ui.spacing().button_padding.x
}

/// The button, filling up while a log downloads. It opens the window, which [`Logs::poll`] draws.
pub fn button(ui: &mut Ui) -> bool {
    let State { blocked, transfer } = ui.data(|d| d.get_temp(state_id())).unwrap_or_default();
    let t = theme::of(ui.ctx());
    let hint = match (&transfer, blocked) {
        (Some(tr), _) => tr!("Downloading log {id}: {pct}%", id = tr.id, pct = percent(tr)),
        (None, Some(why)) => why.into(),
        _ => tr!("Download the vehicle's onboard logs over the MAVLink connection (several times faster than MAVFTP)").into(),
    };
    // Painted under the text, once the button's place is known.
    let under = [ui.painter().add(Shape::Noop), ui.painter().add(Shape::Noop)];
    let mut button = egui::Button::new(LABEL.tr());
    if transfer.is_some() {
        button = button.fill(Color32::TRANSPARENT);
    }
    let r = ui.add_enabled(blocked.is_none() || transfer.is_some(), button);
    if let Some(tr) = &transfer {
        let done = r.rect.with_max_x(r.rect.left() + r.rect.width() * percent(tr) as f32 / 100.0);
        ui.painter().set(under[0], Shape::rect_filled(r.rect, 3.0, t.bg_raised));
        ui.painter().set(under[1], Shape::rect_filled(done, 3.0, t.accent.gamma_multiply(0.45)));
    }
    let clicked = r.on_hover_text(&hint).on_disabled_hover_text(&hint).clicked();
    if clicked {
        ui.data_mut(|d| d.insert_temp(asked_id(), true));
        // The window is in the main one: a popped-out one may cover it.
        if ui.ctx().viewport_id() != ViewportId::ROOT {
            ui.ctx().send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
        }
        ui.ctx().request_repaint_of(ViewportId::ROOT);
    }
    clicked
}

#[derive(Default)]
pub struct Logs {
    /// Where they are saved instead of the logs folder (tests).
    dir: Option<PathBuf>,
    /// A saved log to open on REVIEW.
    open: Option<PathBuf>,

    window: bool,
    /// The vehicle and link the list came from.
    of: Option<(u8, u64)>,
    /// The latest first; None: not listed yet.
    logs: Option<Vec<VehicleLog>>,
    error: Option<String>,
    ticked: BTreeSet<u16>,
    listing: Job<Vec<VehicleLog>>,
    batch: Job<Outcome>,
    cancel: Arc<AtomicBool>,
    shared: Arc<Mutex<Shared>>,
}

/// Why logs can't be downloaded now.
fn blocked(cx: &Cx) -> Option<&'static str> {
    let live = cx
        .live()
        .filter(|_| cx.snapshot.is_some_and(|s| s.playback_ms.is_none() && s.link == cx.commands.hub.link_id()));
    match live {
        None => Some(tr!("Connect to the vehicle first")),
        Some(v) => v.armed.then_some(tr!("Disarm first: the vehicle sends its logs only while disarmed")),
    }
}

fn percent(t: &Transfer) -> u64 {
    (100 * t.done).checked_div(t.total).unwrap_or(0).min(100)
}

/// "Log 12 (2 of 3): 45% of 1.2 MB"
fn progress_text(t: &Transfer) -> String {
    let (log, pct, size) = (t.id, percent(t), size(t.total as f64));
    if t.count > 1 {
        tr!(
            "Log {log} ({index} of {count}): {pct}% of {size}",
            log,
            index = t.index,
            count = t.count,
            pct,
            size
        )
    } else {
        tr!("Log {log}: {pct}% of {size}", log, pct, size)
    }
}

/// "12/8/2026, 2:03:22 PM", in this PC's time zone.
fn date(unix: u32) -> String {
    let t = from_unix_local(unix.into());
    let (hour, half) = (t.hour % 12, if t.hour < 12 { "AM" } else { "PM" });
    let hour = if hour == 0 { 12 } else { hour };
    format!("{}/{}/{}, {hour}:{:02}:{:02} {half}", t.month, t.day, t.year, t.minute, t.second)
}

/// Whether MCS can open the log: ArduPilot's .bin, PX4's .ulg.
fn can_open(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin") || e.eq_ignore_ascii_case("ulg"))
}

/// Copy `log` into the vehicle's folder inside `root`; the file it was saved as. It has its final
/// name only once it is whole; a file there already is never replaced.
fn save(hub: &Hub, sysid: u8, link: u64, log: &VehicleLog, root: &Path, cancel: &AtomicBool, progress: &dyn Fn(u64, u64)) -> Result<PathBuf, String> {
    let mut logs = LogDownload::new(hub, link, sysid, cancel)?;
    let folder = root.join(hub.vehicle_log_folder(sysid)?);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    // "log 12" alone when the vehicle didn't know the time.
    let name = match log.time_utc {
        Some(t) => format!("{} log {}", from_unix_local(t.into()).file_stamp(), log.id),
        None => format!("log {}", log.id),
    };
    // PX4 writes ULog files.
    let extension = if hub.firmware_of(sysid) == Firmware::Px4 { "ulg" } else { "bin" };
    let part = free_path(&folder, &name, "part");
    // Only a file this call created is removed if it fails.
    let file = File::create_new(&part).map_err(|e| format!("{}: {e}", part.display()))?;
    let fetch = || {
        let mut out = BufWriter::with_capacity(256 * 1024, file);
        logs.download(log, &mut out, progress)?;
        out.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())?;
        if logs.cancelled() {
            return Err("cancelled".to_string());
        }
        publish(&part, &folder, &name, extension)
    };
    let saved = fetch();
    if saved.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    saved
}

impl Logs {
    fn busy(&self) -> bool {
        self.listing.busy() || self.batch.busy()
    }

    /// The selected vehicle, on the link open now.
    fn current(cx: &Cx) -> Option<(u8, u64)> {
        Some((cx.vehicle?.sysid, cx.commands.hub.link_id()))
    }

    fn list(&mut self, ctx: &Context, cx: &Cx) {
        let Some(of) = Self::current(cx).filter(|_| !self.busy()) else {
            return;
        };
        if self.of != Some(of) {
            self.logs = None;
            self.ticked.clear();
            self.shared = Arc::default();
        }
        (self.of, self.error) = (Some(of), None);
        self.cancel = Arc::default();
        let (hub, cancel) = (cx.commands.hub.clone(), self.cancel.clone());
        self.listing.start(ctx, "log list", move || LogDownload::new(&hub, of.1, of.0, &cancel)?.list());
    }

    /// Download the ticked logs, one after the other (none if the list is another vehicle's or
    /// link's).
    fn download(&mut self, ctx: &Context, cx: &Cx) {
        let Some((sysid, link)) = self.of.filter(|_| !self.busy() && self.of == Self::current(cx)) else {
            return;
        };
        // Oldest first when several are picked, as they were flown.
        let logs: Vec<VehicleLog> = self.chosen().rev().copied().collect();
        self.cancel = Arc::default();
        let (hub, cancel, shared) = (cx.commands.hub.clone(), self.cancel.clone(), self.shared.clone());
        let (dir, repaint) = (self.dir.clone().unwrap_or_else(mcs_pages::tlog::folder), ctx.clone());
        self.batch.start(ctx, "log download", move || {
            let root = dir;
            let mut r = Outcome::default();
            for (i, log) in logs.iter().enumerate() {
                lock(&shared).transfer = Some(Transfer {
                    id: log.id,
                    done: 0,
                    total: log.size.into(),
                    started: Instant::now(),
                    index: i + 1,
                    count: logs.len(),
                });
                let progress = |done, total| {
                    if let Some(t) = &mut lock(&shared).transfer {
                        (t.done, t.total) = (done, total);
                    }
                    repaint.request_repaint_after(Duration::from_millis(100));
                };
                match save(&hub, sysid, link, log, &root, &cancel, &progress) {
                    Ok(path) => {
                        lock(&shared).saved.insert(log.id, path.clone());
                        r.saved.push(path);
                    }
                    Err(e) if e == "cancelled" => break,
                    Err(e) => {
                        r.failed.push(tr!("Log {id}: {error}", id = log.id, error = e));
                        // Armed, or the link gone: the others would fail alike.
                        if ["armed", "the link changed", "not connected"].iter().any(|w| e.contains(w)) {
                            break;
                        }
                    }
                }
                if cancel.load(Ordering::SeqCst) {
                    break;
                }
            }
            Ok(r)
        });
    }

    fn chosen(&self) -> impl DoubleEndedIterator<Item = &VehicleLog> {
        self.logs.iter().flatten().filter(|l| self.ticked.contains(&l.id))
    }

    /// A saved log whose Review was clicked.
    pub fn take_open(&mut self) -> Option<PathBuf> {
        self.open.take()
    }

    /// Every frame, whether or not a button shows: takes what the work brought, and draws the window.
    pub fn poll(&mut self, ctx: &Context, cx: &Cx) {
        self.take_results(ctx);
        let state = State {
            blocked: blocked(cx),
            transfer: lock(&self.shared).transfer.clone(),
        };
        ctx.data_mut(|d| d.insert_temp(state_id(), state.clone()));
        if ctx.data_mut(|d| d.remove_temp::<bool>(asked_id())).is_some() {
            self.window = true;
            // Listed again on opening, unless the list is this vehicle's.
            if self.logs.is_none() {
                self.of = None;
            }
        }
        if self.window {
            self.window(ctx, cx, state.blocked, state.transfer);
        }
    }

    fn take_results(&mut self, ctx: &Context) {
        match self.listing.take() {
            Some(Ok(logs)) => self.logs = Some(logs),
            Some(Err(e)) if e != "cancelled" => (self.logs, self.error) = (None, Some(e)),
            _ => {}
        }
        let Some(r) = self.batch.take() else { return };
        let saved = {
            let mut s = lock(&self.shared);
            s.transfer = None;
            s.saved.clone()
        };
        self.ticked.retain(|id| !saved.contains_key(id));
        // "Open log…" starts there next.
        if let Some(dir) = r.as_ref().ok().and_then(|r| r.saved.last()?.parent()) {
            LAST_DIR.set(&dir.display().to_string());
        }
        match r {
            Err(e) => toast::bad(ctx, format!("{}\n{e}", tr!("Not downloaded:"))),
            Ok(r) if !r.failed.is_empty() => toast::bad(ctx, format!("{}\n{}", tr!("Not downloaded:"), r.failed.join("\n"))),
            Ok(r) => match r.saved.as_slice() {
                [] => {}
                [one] => toast::info(ctx, tr!("Downloaded {name}", name = file_name(one))),
                many => toast::info(ctx, tr!("Downloaded {n} log" | "Downloaded {n} logs" % many.len())),
            },
        }
    }

    fn window(&mut self, ctx: &Context, cx: &Cx, blocked: Option<&str>, transfer: Option<Transfer>) {
        // On opening, and when another vehicle or link is chosen meanwhile: at once, or once what
        // runs ends. A list that failed is asked for again with Refresh.
        if blocked.is_none() && self.of != Self::current(cx) {
            self.list(ctx, cx);
        }
        let t = theme::of(ctx);
        let frame = egui::Frame::new().fill(t.bg_panel).stroke(Stroke::new(1.0, t.border)).corner_radius(6.0);
        let modal = egui::Modal::new(Id::unique("vehicle logs"))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(128));
        let screen = ctx.content_rect().size();
        let shown = modal.show(ctx, |ui| {
            ui.set_width(WIDTH.min(screen.x * 0.92));
            ui.spacing_mut().item_spacing.y = 0.0;
            let line = |ui: &Ui, y: f32| {
                ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, t.border));
            };
            let head = egui::Frame::new().inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Download logs from the vehicle")).font(theme::bold(13.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let off = (self.busy() || blocked.is_some()).then_some(blocked.unwrap_or_default());
                        if kit::button(ui, tr!("Refresh"), Look::Plain, off, tr!("Ask the vehicle for its logs again")) {
                            self.list(ctx, cx);
                        }
                    });
                });
            });
            line(ui, head.response.rect.bottom());

            let list = vec2(ui.available_width(), 340.0_f32.min(screen.y * 0.5));
            let (rect, _) = ui.allocate_exact_size(list, Sense::hover());
            // Children of their own, here and in the rows: a scope would pull what follows up to its end.
            let close = self.rows(&mut ui.new_child(egui::UiBuilder::new().max_rect(rect)));
            line(ui, rect.bottom());

            // The line keeps its room, so nothing moves while a log downloads.
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
            self.progress(ui, rect.shrink2(vec2(14.0, 0.0)), blocked, transfer.as_ref());
            line(ui, rect.bottom());

            let actions = egui::Frame::new().inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.actions(ui, ctx, cx, blocked))
                    .inner
            });
            close || actions.inner
        });
        if shown.inner || shown.should_close() {
            self.window = false;
        }
    }

    fn progress(&self, ui: &Ui, r: Rect, blocked: Option<&str>, transfer: Option<&Transfer>) {
        let t = theme::of(ui.ctx());
        let font = FontId::proportional(12.0);
        let Some(tr) = transfer else {
            let text = blocked.unwrap_or(tr!(
                "Saved in the logs folder, in this vehicle's own folder. You can close this window while it downloads."
            ));
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, text, font, t.text_muted);
            return;
        };
        let bar = Rect::from_min_size(pos2(r.left(), r.center().y - 14.0), vec2(r.width(), 8.0));
        let done = bar.width() * (tr.done as f32 / tr.total.max(1) as f32).min(1.0);
        ui.painter().rect_filled(bar, 4.0, t.bg_input);
        ui.painter().rect_filled(bar.with_max_x(bar.left() + done), 4.0, t.accent);
        let rate = kit::rate(tr.done, tr.total, tr.started).map_or(String::new(), |r| format!(" · {r}"));
        let at = pos2(r.left(), r.center().y + 7.0);
        ui.painter().text(at, Align2::LEFT_CENTER, progress_text(tr) + &rate, font, t.text);
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }

    /// Right to left; whether to close.
    fn actions(&mut self, ui: &mut Ui, ctx: &Context, cx: &Cx, blocked: Option<&str>) -> bool {
        let close = ui.button(tr!("Close")).clicked();
        if kit::button(ui, tr!("Cancel"), Look::Plain, (!self.busy()).then_some(""), "") {
            self.cancel.store(true, Ordering::SeqCst);
        }
        let (n, bytes) = self.chosen().fold((0, 0.0), |(n, b), l| (n + 1, b + f64::from(l.size)));
        let off = (self.busy() || blocked.is_some() || n == 0).then_some(blocked.unwrap_or_default());
        if kit::button(ui, tr!("Download"), Look::Primary, off, "") {
            self.download(ctx, cx);
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            if n > 0 {
                ui.label(
                    RichText::new(tr!("{chosenCount} selected, {chosenSize}", chosenCount = n, chosenSize = size(bytes)))
                        .size(11.0)
                        .weak(),
                );
            }
        });
        close
    }

    /// The list; whether to close (a log was opened).
    fn rows(&mut self, ui: &mut Ui) -> bool {
        let t = theme::of(ui.ctx());
        let note = |ui: &mut Ui, text: String| {
            egui::Frame::new().inner_margin(16.0).show(ui, |ui| ui.weak(text));
            false
        };
        if self.listing.busy() {
            return note(ui, tr!("Asking the vehicle for its logs… (a full card takes a few seconds)").into());
        }
        if let Some(e) = &self.error {
            return note(ui, tr!("Could not list the logs: {error}", error = e));
        }
        let logs = match &self.logs {
            None => return false,
            Some(l) if l.is_empty() => return note(ui, tr!("No logs on the vehicle.").into()),
            Some(l) => l.clone(),
        };
        let saved = lock(&self.shared).saved.clone();
        let busy = self.busy();
        let mut close = false;
        // Columns: the box, the number, the date, the size (right), what was saved (right).
        let width = ui.available_width() - ui.spacing().scroll.allocated_width();
        let x = [8.0, 36.0, 100.0, width - 178.0, width - 8.0];
        let (head, _) = ui.allocate_exact_size(vec2(width, 25.0), Sense::hover());
        let bold = theme::bold(12.0);
        for (at, align, text) in [
            (x[1], Align2::LEFT_CENTER, tr!("onboard log" => "Log")),
            (x[2], Align2::LEFT_CENTER, tr!("Date")),
            (x[3], Align2::RIGHT_CENTER, tr!("Size")),
        ] {
            ui.painter().text(pos2(head.left() + at, head.center().y), align, text, bold.clone(), t.text);
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, t.border));
        egui::ScrollArea::vertical()
            .id_salt("vehicle logs")
            .auto_shrink(false)
            .show_rows(ui, ROW, logs.len(), |ui, range| {
                for l in logs.get(range).unwrap_or_default() {
                    let (r, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
                    let empty = l.size == 0;
                    let color = if empty { t.text_muted } else { t.text };
                    // The number and the date tick it too.
                    let on = !busy && !empty;
                    let label = r.with_min_x(r.left() + x[1]).with_max_x(r.left() + x[3] - 70.0);
                    let mut label = ui.interact(label, Id::unique("vehicle log").with(l.id), if on { Sense::click() } else { Sense::hover() });
                    if ui.rect_contains_pointer(r) {
                        ui.painter().rect_filled(r, 0.0, t.text.gamma_multiply(0.05));
                    }
                    ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, t.row_line));
                    let mut ticked = self.ticked.contains(&l.id);
                    let place = Rect::from_min_size(pos2(r.left() + x[0], r.top() + 2.0), vec2(20.0, ROW - 4.0));
                    let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(place));
                    let mut toggled = cell.add_enabled(on, egui::Checkbox::without_text(&mut ticked)).changed();
                    if label.clicked() {
                        (ticked, toggled) = (!ticked, true);
                    }
                    if toggled && ticked {
                        self.ticked.insert(l.id);
                    } else if toggled {
                        self.ticked.remove(&l.id);
                    }
                    let font = FontId::proportional(12.0);
                    let text = |at: f32, align, text: String, color| ui.painter().text(pos2(r.left() + at, r.center().y), align, text, font.clone(), color);
                    text(x[1], Align2::LEFT_CENTER, l.id.to_string(), color);
                    match l.time_utc {
                        Some(s) => _ = text(x[2], Align2::LEFT_CENTER, date(s), color),
                        None => {
                            text(x[2], Align2::LEFT_CENTER, tr!("log date" => "unknown").into(), t.text_muted);
                            label = label.on_hover_text(tr!("The vehicle had no GPS time when it wrote this log"));
                        }
                    }
                    _ = label;
                    let bytes = if empty {
                        tr!("log with no data" => "empty").into()
                    } else {
                        size(l.size.into())
                    };
                    text(x[3], Align2::RIGHT_CENTER, bytes, color);
                    if let Some(path) = saved.get(&l.id) {
                        let place = Rect::from_min_max(pos2(r.left() + x[3] + 10.0, r.top() + 3.0), pos2(r.left() + x[4], r.bottom() - 3.0));
                        let right = egui::UiBuilder::new().max_rect(place).layout(Layout::right_to_left(Align::Center));
                        close |= self.saved_buttons(&mut ui.new_child(right), path);
                    }
                }
            });
        close
    }

    fn saved_buttons(&mut self, ui: &mut Ui, path: &Path) -> bool {
        ui.spacing_mut().interact_size.y = 20.0;
        ui.spacing_mut().button_padding.y = 1.0;
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.style_mut().override_font_id = Some(FontId::proportional(12.0));
        if ui
            .button(tr!("Show file"))
            .on_hover_text(tr!("Show in its folder: {saved}", saved = path.display()))
            .clicked()
        {
            let (ctx, path) = (ui.ctx().clone(), path.to_path_buf());
            // A folder on a drive that sleeps takes a while.
            let shown = mcs_platform::spawn("show file", move || {
                if let Err(e) = reveal(&path) {
                    toast::bad(&ctx, e);
                }
            });
            if let Err(e) = shown {
                log::warn!("show file: {e}");
            }
        }
        let review = can_open(path)
            && ui
                .button(tr!("Review"))
                .on_hover_text(tr!("Open on REVIEW: {saved}", saved = path.display()))
                .clicked();
        if review {
            self.open = Some(path.to_path_buf());
        }
        review
    }
}

#[cfg(test)]
mod tests {
    use super::super::Page;
    use super::super::bench::Bench;
    use super::super::files_fake::{Rig, bytes, wait};
    use super::super::kit::NoParams;
    use super::*;
    use mcs_pages::Commands;
    use mcs_pages::messages::{Inbox, Messages};
    use mcs_vehicle::ftp_fake::FakeFtp;
    use mcs_vehicle::log_fake::{FakeLog, FakeLogs};

    #[test]
    fn dates_and_progress() {
        let shown = date(1_796_550_000);
        assert!(shown.contains("/2026, ") && (shown.ends_with("AM") || shown.ends_with("PM")), "{shown}");
        let mut t = Transfer {
            id: 12,
            done: 45,
            total: 100,
            started: Instant::now(),
            index: 2,
            count: 3,
        };
        assert_eq!(progress_text(&t), "Log 12 (2 of 3): 45% of 100 B");
        (t.count, t.total) = (1, 0);
        assert_eq!(progress_text(&t), "Log 12: 0% of 0 B");
        assert!(can_open(Path::new("a.BIN")) && can_open(Path::new("a.ulg")) && !can_open(Path::new("a.txt")));
    }

    #[test]
    fn a_downloaded_log_opens_on_review() {
        let mut b = Bench::new(false, "SYSID_THISMAV 1");
        b.open(Page::Osd);
        let log = |id| VehicleLog { id, size: 900, time_utc: None };
        // Never read: only the names count here.
        let saved = [(1, PathBuf::from("log 1.bin")), (2, PathBuf::from("log 2.txt"))];
        let of = (b.vehicle().unwrap().sysid, b.hub.link_id());
        let l = &mut b.setup.files.logs;
        lock(&l.shared).saved = saved.into();
        (l.logs, l.of, l.window) = (Some(vec![log(2), log(1)]), Some(of), true);
        b.wait(50);
        let count = |b: &Bench, what: &str| b.texts.iter().filter(|(t, _)| t == what).count();
        assert_eq!(
            (count(&b, "Show file"), count(&b, "Review")),
            (2, 1),
            "only a log Review can read: {:#?}",
            b.texts
        );
        assert_eq!(b.setup.take_log(), None);
        b.click("Review");
        assert_eq!(b.setup.take_log(), Some("log 1.bin".into()));
        assert_eq!(b.setup.take_log(), None, "once");
        assert!(!b.setup.files.logs.window, "the window made way for it");
    }

    #[test]
    fn lists_downloads_and_refuses_while_armed() {
        let log = |n, time_utc| FakeLog { data: bytes(n), time_utc };
        let rig = Rig::with_logs(
            FakeFtp::default(),
            FakeLogs::new(vec![log(5000, 0), log(900, 1_796_550_000), log(4_000_000, 0)]),
        );
        let ctx = Context::default();
        let inbox = Inbox::default();
        let commands = Commands {
            hub: rig.hub.clone(),
            inbox: inbox.clone(),
            transfer: mcs_pages::transfer::Transfer::default(),
        };
        let messages = Messages::new(inbox, &ctx);
        let dir = std::env::temp_dir().join(format!("mcs-native-logs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut logs = Logs {
            dir: Some(dir.clone()),
            ..Default::default()
        };
        let mut with = |f: &mut dyn FnMut(&mut Logs, &Cx)| {
            let snapshot = rig.hub.snapshot();
            let cx = Cx {
                vehicle: snapshot.vehicles.first(),
                snapshot: Some(&snapshot),
                commands: &commands,
                messages: &messages,
                params: &NoParams,
            };
            logs.poll(&ctx, &cx);
            f(&mut logs, &cx);
            logs.busy()
        };
        with(&mut |l, cx| l.list(&ctx, cx));
        wait("the list", || !with(&mut |_, _| {}));
        with(&mut |l, _| {
            let ids: Vec<u16> = l.logs.iter().flatten().map(|l| l.id).collect();
            assert_eq!(ids, [3, 2, 1], "the latest first; {:?}", l.error);
            l.ticked = [1, 2].into();
        });
        with(&mut |l, cx| l.download(&ctx, cx));
        wait("the logs", || !with(&mut |_, _| {}));
        assert!(toast::texts(&ctx).contains(&"Downloaded 2 logs".to_string()), "{:?}", toast::texts(&ctx));
        with(&mut |l, _| {
            assert!(l.ticked.is_empty());
            let saved = lock(&l.shared).saved.clone();
            assert_eq!(std::fs::read(&saved[&1]).unwrap(), bytes(5000));
            assert_eq!(std::fs::read(&saved[&2]).unwrap(), bytes(900));
            assert_eq!(file_name(&saved[&1]), "log 1.bin");
            assert!(saved[&1].starts_with(&dir));
            l.ticked = [1].into();
        });
        // Again: beside the first, never over it.
        with(&mut |l, cx| l.download(&ctx, cx));
        wait("the log", || !with(&mut |_, _| {}));
        with(&mut |l, _| {
            let again = lock(&l.shared).saved[&1].clone();
            assert_eq!(file_name(&again), "log 1 (2).bin");
            assert_eq!(std::fs::read_dir(again.parent().unwrap()).unwrap().count(), 3, "no part left");
            l.ticked = [1].into();
        });

        // Cancelled halfway: nothing of it stays, and it isn't a failure.
        with(&mut |l, cx| {
            l.ticked = [3].into();
            l.download(&ctx, cx);
        });
        let half = |l: &Logs| lock(&l.shared).transfer.as_ref().is_some_and(|t| t.done > 0);
        let mut cancelled = false;
        wait("the cancel", || {
            !with(&mut |l, _| {
                if half(l) {
                    l.cancel.store(true, Ordering::SeqCst);
                    cancelled = true;
                }
            })
        });
        assert!(cancelled && !toast::texts(&ctx).iter().any(|t| t.starts_with("Not")));
        with(&mut |l, _| {
            let s = lock(&l.shared);
            assert!(!s.saved.contains_key(&3) && s.transfer.is_none());
            assert_eq!(std::fs::read_dir(s.saved[&1].parent().unwrap()).unwrap().count(), 3);
            drop(s);
            l.ticked = [1].into();
        });

        rig.arm(true);
        with(&mut |l, cx| {
            assert!(blocked(cx).is_some_and(|w| w.starts_with("Disarm first")));
            l.download(&ctx, cx);
        });
        wait("the refusal", || !with(&mut |_, _| {}));
        assert!(toast::texts(&ctx).iter().any(|t| t.starts_with("Not downloaded:\nLog 1:")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
