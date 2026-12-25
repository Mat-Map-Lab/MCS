//! What the vehicles and MCS said: the Messages panel. The link's threads only drop messages in
//! the inbox, so drawing the panel never holds them up.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense};
use mcs_vehicle::hub::HubEvent;

use crate::theme::{self, Theme};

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

    /// A message from MCS itself.
    pub fn say(&self, severity: u8, text: impl Into<String>) {
        self.put(0, severity, text.into(), false);
    }

    /// The Hub's events, worded as the app words them.
    pub fn take(&self, e: HubEvent) {
        match e {
            HubEvent::StatusText(s) => {
                crate::spoken::heard(&s);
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
                    Some(e) if l.reconnecting => self.say(2, format!("Link lost ({link}): {e}. Reconnecting when the port is back…")),
                    Some(e) => self.say(2, format!("Link lost ({link}): {e}")),
                    None if l.connected => self.say(6, format!("Connected: {link}")),
                    None => self.say(6, format!("Disconnected: {link}")),
                }
            }
            HubEvent::VehicleFound { sysid } => self.say(6, format!("Vehicle found: system id {sysid}")),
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
struct Filter(u8, &'static str);

const FILTERS: [Filter; 4] = [
    Filter(7, "Everything"),
    Filter(6, "Info and above"),
    Filter(4, "Warnings and errors"),
    Filter(3, "Errors only"),
];
const SEVERITY: [&str; 8] = ["EMERG", "ALERT", "CRIT", "ERROR", "WARN", "NOTICE", "INFO", "DEBUG"];

pub struct Messages {
    pub inbox: Inbox,
    /// Newest first.
    list: VecDeque<Message>,
    filter: Filter,
    /// What each vehicle on this link last said of its GCS failsafe: on or not, and its words.
    /// Kept apart from the list, whose end drops off.
    gcs_failsafe: HashMap<u8, (bool, String)>,
}

impl Messages {
    pub fn new(inbox: Inbox, ctx: &egui::Context) -> Self {
        let _ = inbox.0.ctx.set(ctx.clone());
        Self {
            inbox,
            list: VecDeque::new(),
            filter: FILTERS[0],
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
            self.list.push_front(m);
        }
        self.list.truncate(MOST);
    }

    /// The vehicle's last words, for as long as the HUD shows them.
    pub fn latest_of(&self, sysid: u8, within: Duration) -> Option<&Message> {
        let m = self.list.iter().find(|m| m.vehicle && m.sysid == sysid)?;
        (m.at.elapsed() < within).then_some(m)
    }

    pub fn gcs_failsafe(&self, sysid: u8) -> Option<&(bool, String)> {
        self.gcs_failsafe.get(&sysid)
    }

    /// What this vehicle said from then on, newest first.
    pub fn since(&self, sysid: Option<u8>, then: Instant) -> impl Iterator<Item = &Message> {
        let new = self.list.iter().take_while(move |m| m.at >= then);
        new.filter(move |m| m.vehicle && Some(m.sysid) == sysid)
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let t = theme::of(ui.ctx());
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("severity")
                .selected_text(self.filter.1)
                .width(150.0)
                .show_ui(ui, |ui| {
                    for f in FILTERS {
                        ui.selectable_value(&mut self.filter, f, f.1);
                    }
                });
            if ui.button("Clear").clicked() {
                self.list.clear();
            }
        });
        let shown: Vec<&Message> = self.list.iter().filter(|m| m.severity <= self.filter.0).collect();
        if shown.is_empty() {
            ui.label(RichText::new("No messages").color(t.text_muted));
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 19.0, shown.len(), |ui, rows| {
            for m in &shown[rows] {
                row(ui, t, m);
            }
        });
    }
}

fn row(ui: &mut egui::Ui, t: Theme, m: &Message) {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 19.0), Sense::hover());
    let p = ui.painter();
    p.hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0, t.row_line));
    let color = match m.severity {
        0..=3 if t.light => t.danger_text,
        0..=3 => Color32::from_rgb(0xff, 0x60, 0x60),
        4 => t.warn,
        5 | 6 => t.accent,
        _ => t.text_muted,
    };
    let at = mcs_util::local_time::from_unix_local(m.time / 1000);
    let from = if m.vehicle { format!("SYS{}", m.sysid) } else { "GCS".into() };
    let small = FontId::proportional(12.0);
    let mid = |x: f32| egui::pos2(rect.left() + x, rect.center().y);
    let time = format!("{:02}:{:02}:{:02}", at.hour, at.minute, at.second);
    p.text(mid(2.0), Align2::LEFT_CENTER, time, small.clone(), t.text_muted);
    p.text(mid(70.0), Align2::LEFT_CENTER, from, small.clone(), t.text_muted);
    let name = SEVERITY[usize::from(m.severity.min(7))];
    p.text(mid(114.0), Align2::LEFT_CENTER, name, theme::bold(11.0), color);
    let mut job = egui::text::LayoutJob::simple_singleline(m.text.clone(), small, if m.severity <= 4 { color } else { t.text });
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 172.0).max(20.0));
    let text = p.layout_job(job);
    let cut = text.elided;
    p.galley(egui::pos2(rect.left() + 170.0, rect.center().y - text.size().y / 2.0), text, t.text);
    if cut {
        r.on_hover_text(&m.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_vehicle::hub::StatusText;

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
        assert_eq!((m.list.len(), m.list[0].text.as_str()), (MOST, "Crash: Disarming"));
        assert!(m.latest_of(7, Duration::from_secs(8)).is_some() && m.latest_of(1, Duration::from_secs(8)).is_none());
    }
}
