//! What the vehicles and MCS said: the Messages panel. The link's threads only drop messages in
//! the inbox, so drawing the panel never holds them up.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use egui::{self, Color32, FontId, RichText, Sense};
use mcs_vehicle::hub::{HubEvent, StatusText};

use mcs_ui::i18n::Msg;
use mcs_ui::theme::{self, Theme};
use mcs_ui::{msg, tr};

const MOST: usize = 1000;

#[derive(Clone, Debug)]
pub struct Message {
    /// Unix time, ms.
    pub time: u64,
    /// When it came in here.
    pub at: Instant,
    pub sysid: u8,
    /// MAV_SEVERITY: 0 the worst, 7 debug.
    pub severity: u8,
    pub text: String,
    /// From the vehicle, not from MCS.
    pub vehicle: bool,
}

#[derive(Default)]
struct Shared {
    new: Mutex<Vec<Message>>,
    ctx: OnceLock<egui::Context>,
    /// Told what a vehicle says, when it says it.
    heard: OnceLock<fn(&StatusText)>,
}

/// Where messages are put, from any thread.
#[derive(Clone, Default)]
pub struct Inbox(Arc<Shared>);

impl Inbox {
    fn put(&self, sysid: u8, severity: u8, text: String, vehicle: bool) {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let message = Message {
            time,
            at: Instant::now(),
            sysid,
            severity,
            text,
            vehicle,
        };
        let mut new = self.0.new.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // Nobody draws while the window is minimized.
        if new.len() >= MOST {
            new.remove(0);
        }
        new.push(message);
        drop(new);
        if let Some(ctx) = self.0.ctx.get() {
            ctx.request_repaint();
        }
    }

    /// Who else hears the vehicles (to speak it), on the link's thread: it must not wait.
    pub fn heard_by(self, heard: fn(&StatusText)) -> Self {
        let _ = self.0.heard.set(heard);
        self
    }

    /// A message from MCS itself.
    pub fn say(&self, severity: u8, text: impl Into<String>) {
        self.put(0, severity, text.into(), false);
    }

    /// The Hub's events, worded as the app words them. In English, whatever the UI's language: they
    /// stand among the vehicle's, and are copied into bug reports.
    pub fn take(&self, e: HubEvent) {
        match e {
            HubEvent::StatusText(s) => {
                if let Some(heard) = self.0.heard.get() {
                    heard(&s);
                }
                self.put(s.sysid, s.severity, s.text, true);
            }
            HubEvent::GcsMessage(s) => self.put(s.sysid, s.severity, s.text, false),
            HubEvent::CommandAck(a) => {
                let severity = if a.accepted { 6 } else { 4 };
                self.put(a.sysid, severity, format!("{}: {}", a.command, a.result), false);
            }
            HubEvent::Link(l) => {
                let link = l.description;
                match l.error {
                    Some(e) if l.reconnecting => self.say(2, tr!("Link lost ({link}): {error}. Reconnecting when the port is back…", link, error = e)),
                    Some(e) => self.say(2, tr!("Link lost ({link}): {error}", link, error = e)),
                    None if l.connected => self.say(6, tr!("Connected: {link}", link)),
                    None => self.say(6, tr!("Disconnected: {link}", link)),
                }
            }
            HubEvent::VehicleFound { sysid } => self.say(6, tr!("Vehicle found: system id {sysid}", sysid)),
        }
    }
}

/// The vehicle says its GCS failsafe tripped (true) or cleared. ArduPilot's words, by firmware
/// (src/vehicle/gcsFailsafeReports.ts).
fn gcs_failsafe(text: &str) -> Option<bool> {
    if text.starts_with("MYGCS: heartbeat lost") {
        return Some(true);
    }
    let rest = ["GCS Failsafe", "GCS + Battery Failsafe"].iter().find_map(|s| text.strip_prefix(s))?;
    Some(![" Cleared", " Off"].iter().any(|s| rest.starts_with(s)))
}

#[derive(Clone, Copy, PartialEq)]
struct Filter(u8, Msg);

const FILTERS: [Filter; 4] = [
    Filter(7, msg!("Everything")),
    Filter(6, msg!("Info and above")),
    Filter(4, msg!("Warnings and errors")),
    Filter(3, msg!("Errors only")),
];
const SEVERITY: [&str; 8] = ["EMERG", "ALERT", "CRIT", "ERROR", "WARN", "NOTICE", "INFO", "DEBUG"];

/// What one Messages panel shows, until it is closed.
pub struct Shows {
    filter: Filter,
    /// Only what came after this.
    cleared: Option<Instant>,
}

impl Default for Shows {
    fn default() -> Self {
        Self {
            filter: FILTERS[0],
            cleared: None,
        }
    }
}

pub struct Messages {
    pub inbox: Inbox,
    /// Newest first.
    list: VecDeque<Row>,
    /// What each vehicle on this link last said of its GCS failsafe: on or not, and its words.
    /// Kept apart from the list, whose end drops off.
    gcs_failsafe: HashMap<u8, (bool, String)>,
}

/// A message with what drawing it needs, worked out once.
struct Row {
    m: Message,
    /// Its time as Windows writes times.
    clock: String,
    /// Its height when this wide.
    laid: Option<(f32, f32)>,
}

impl Messages {
    pub fn new(inbox: Inbox, ctx: &egui::Context) -> Self {
        let _ = inbox.0.ctx.set(ctx.clone());
        Self {
            inbox,
            list: VecDeque::new(),
            gcs_failsafe: HashMap::new(),
        }
    }

    /// Every frame, whether or not the panel shows.
    pub fn poll(&mut self) {
        let new = std::mem::take(&mut *self.inbox.0.new.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        for m in new {
            if !m.vehicle && m.text.starts_with("Connected: ") {
                // Another link: the same id may be another vehicle.
                self.gcs_failsafe.clear();
            } else if let Some(on) = gcs_failsafe(&m.text).filter(|_| m.vehicle) {
                self.gcs_failsafe.insert(m.sysid, (on, m.text.clone()));
            }
            let clock = clock(m.time);
            self.list.push_front(Row { m, clock, laid: None });
        }
        self.list.truncate(MOST);
    }

    /// The vehicle's last words, for as long as the HUD shows them.
    pub fn latest_of(&self, sysid: u8, within: Duration) -> Option<&Message> {
        let m = self.list.iter().map(|r| &r.m).find(|m| m.vehicle && m.sysid == sysid)?;
        (m.at.elapsed() < within).then_some(m)
    }

    pub fn gcs_failsafe(&self, sysid: u8) -> Option<&(bool, String)> {
        self.gcs_failsafe.get(&sysid)
    }

    /// All of them, newest first (for tests, here and in the app).
    pub fn texts(&self) -> Vec<&str> {
        self.list.iter().map(|r| r.m.text.as_str()).collect()
    }

    /// What this vehicle said from then on, newest first.
    pub fn since(&self, sysid: Option<u8>, then: Instant) -> impl Iterator<Item = &Message> {
        let new = self.list.iter().map(|r| &r.m).take_while(move |m| m.at >= then);
        new.filter(move |m| m.vehicle && Some(m.sysid) == sysid)
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, shows: &mut Shows) {
        let t = theme::of(ui.ctx());
        let filter = &mut shows.filter;
        ui.horizontal(|ui| {
            ui.label(tr!("messages filter: which severities to show" => "Show"));
            egui::ComboBox::from_id_salt("severity")
                .selected_text(filter.1.tr())
                .width(150.0)
                .show_ui(ui, |ui| {
                    for f in FILTERS {
                        ui.selectable_value(filter, f, f.1.tr());
                    }
                });
            let clear = ui.button(tr!("clear the message list" => "Clear"));
            if clear.on_hover_text(tr!("Empty this panel's list")).clicked() {
                shows.cleared = Some(Instant::now());
            }
        });
        ui.add_space(2.0);
        let (least, from) = (shows.filter.0, shows.cleared);
        let new = self.list.iter_mut().take_while(|r| from.is_none_or(|from| r.m.at > from));
        let mut shown: Vec<&mut Row> = new.filter(|r| r.m.severity <= least).collect();
        if shown.is_empty() {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.label(RichText::new(tr!("No messages.")).color(t.text_muted));
            });
            return;
        }
        let mut copy_all = false;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_viewport(ui, |ui, seen| {
            let width = ui.available_width();
            let left = ui.min_rect().left();
            let mut y = ui.min_rect().top();
            let seen = seen.translate(egui::vec2(0.0, y));
            for r in &mut shown {
                let height = r.height(ui, width);
                if y + height >= seen.top() && y <= seen.bottom() {
                    let rect = egui::Rect::from_min_size(egui::pos2(left, y), egui::vec2(width, height));
                    copy_all |= r.ui(ui, t, rect);
                }
                y += height;
            }
            ui.allocate_rect(egui::Rect::from_min_max(ui.min_rect().min, egui::pos2(left + width, y)), Sense::hover());
        });
        if copy_all {
            let lines: Vec<_> = shown.iter().map(|r| r.line()).collect();
            ui.ctx().copy_text(lines.join("\n"));
        }
    }
}

/// Where the text begins, after the time, who and how bad.
const TEXT: f32 = 200.0;

impl Row {
    fn from(&self) -> String {
        if self.m.vehicle { format!("SYS{}", self.m.sysid) } else { "GCS".into() }
    }

    fn severity(&self) -> &'static str {
        SEVERITY.get(usize::from(self.m.severity)).unwrap_or(&SEVERITY[7])
    }

    fn line(&self) -> String {
        format!("{}  {}  {}  {}", self.clock, self.from(), self.severity(), self.m.text)
    }

    fn height(&mut self, ui: &egui::Ui, width: f32) -> f32 {
        if let Some((w, h)) = self.laid
            && w == width
        {
            return h;
        }
        let wrap = (width - TEXT - 4.0).max(40.0);
        let text = ui.painter().layout(self.m.text.clone(), small(), Color32::WHITE, wrap);
        let h = text.size().y.ceil() + 5.0;
        self.laid = Some((width, h));
        h
    }

    /// Whether all messages are to be copied.
    fn ui(&self, ui: &mut egui::Ui, t: Theme, rect: egui::Rect) -> bool {
        let m = &self.m;
        let mut row = ui.interact(rect, ui.scope_id().with(("message", m.at, &m.text)), Sense::click());
        ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0, t.row_line));
        let color = match m.severity {
            0..=3 if t.light => t.danger_text,
            0..=3 => Color32::from_rgb(0xff, 0x60, 0x60),
            4 => t.warn,
            5 | 6 => t.accent,
            _ => t.text_muted,
        };
        let text = if m.severity <= 4 { color } else { t.text };
        let mut put = |x: f32, to: f32, text: RichText| {
            let at = egui::Rect::from_min_max(rect.min + egui::vec2(x, 2.0), egui::pos2(to, rect.bottom()));
            let place = egui::UiBuilder::new().max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Min));
            // Selectable, over all of a row and over several.
            row |= ui.scope_builder(place, |ui| ui.add(egui::Label::new(text).selectable(true).wrap())).inner;
        };
        let to = |x: f32| rect.left() + x;
        put(2.0, to(76.0), RichText::new(&self.clock).font(small()).color(t.text_muted));
        put(82.0, to(126.0), RichText::new(self.from()).font(small()).color(t.text_muted));
        put(132.0, to(194.0), RichText::new(self.severity()).font(theme::bold(11.0)).color(color));
        put(TEXT, rect.right() - 4.0, RichText::new(&m.text).font(small()).color(text));
        let mut all = false;
        row.context_menu(|ui| {
            if ui.button(tr!("Copy message")).clicked() {
                ui.ctx().copy_text(m.text.clone());
            }
            all = ui.button(tr!("Copy all messages")).clicked();
        });
        all
    }
}

fn small() -> FontId {
    FontId::proportional(12.0)
}

/// The time of day as the user set Windows to write it.
fn clock(unix_ms: u64) -> String {
    let at = mcs_util::local_time::from_unix_local(unix_ms / 1000);
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::SYSTEMTIME;
        use windows::Win32::Globalization::{GetTimeFormatEx, TIME_FORMAT_FLAGS};
        let time = SYSTEMTIME {
            wHour: at.hour.into(),
            wMinute: at.minute.into(),
            wSecond: at.second.into(),
            ..Default::default()
        };
        let mut text = [0; 40];
        // SAFETY: both live through the call; no locale name means the user's.
        let n = unsafe { GetTimeFormatEx(None, TIME_FORMAT_FLAGS(0), Some(&time), None, Some(&mut text)) };
        // With the zero at its end.
        let written = usize::try_from(n).ok().and_then(|n| text.get(..n.checked_sub(1)?));
        if let Some(text) = written.filter(|t| !t.is_empty()) {
            return String::from_utf16_lossy(text);
        }
    }
    format!("{:02}:{:02}:{:02}", at.hour, at.minute, at.second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_and_never_more_than_kept() {
        let mut m = Messages::new(Inbox::default(), &egui::Context::default());
        for i in 0..MOST + 5 {
            m.inbox.say(6, i.to_string());
        }
        m.inbox.take(HubEvent::StatusText(StatusText {
            sysid: 7,
            severity: 2,
            text: "Crash: Disarming".into(),
            time: 0,
        }));
        m.poll();
        assert_eq!((m.list.len(), m.list[0].m.text.as_str()), (MOST, "Crash: Disarming"));
        assert!(m.latest_of(7, Duration::from_secs(8)).is_some() && m.latest_of(1, Duration::from_secs(8)).is_none());
    }

    #[test]
    fn a_long_message_wraps() {
        let ctx = egui::Context::default();
        theme::set_fonts(&ctx);
        let mut m = Messages::new(Inbox::default(), &ctx);
        m.inbox.say(6, "short");
        m.inbox.say(6, "a message with many words ".repeat(10));
        m.poll();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(500.0, 400.0))),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| m.ui(ui, &mut Shows::default())).textures_delta.clear();
        let height = |i: usize| m.list[i].laid.unwrap().1;
        assert!(height(0) > 3.0 * height(1), "{} {}", height(0), height(1));
        assert!(m.list[1].clock.contains(':'));
    }

    #[test]
    fn clearing_one_panel_leaves_the_others() {
        use mcs_ui::draw::testing::Hand;
        let mut m = Messages::new(Inbox::default(), &egui::Context::default());
        m.inbox.say(6, "hello");
        m.poll();
        let (mut one, mut two) = (Shows::default(), Shows::default());
        let mut hand = Hand::new(500.0, 400.0);
        hand.frame(vec![], &mut |ui| m.ui(ui, &mut one));
        hand.click("Clear", egui::PointerButton::Primary, &mut |ui| m.ui(ui, &mut one));
        hand.frame(vec![], &mut |ui| m.ui(ui, &mut one));
        assert!(hand.shows("No messages."));
        hand.frame(vec![], &mut |ui| m.ui(ui, &mut two));
        assert!(hand.shows("hello"));
    }
}
