//! The editor of a video stream (src/panels/video/SourceForm.tsx), in the Video panel and on
//! SETTINGS > Video streams. Nothing is saved until its button is pressed.

use mcs_ui::tr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use egui::{Color32, RichText, Stroke, TextEdit, vec2};
use mcs_video::{RtspTransport, WebStreamKind};

use super::mf;
use super::source::{Device, Kind, STREAMS, Stream, Streams};
use mcs_ui::confirm::Risky;
use mcs_ui::theme;
use mcs_ui::theme::primary;

const WIDTH: f32 = 440.0;
/// How often a list of devices is looked up while it shows.
const LOOK: Duration = Duration::from_secs(3);

fn web_streams() -> [(WebStreamKind, &'static str); 4] {
    [
        (WebStreamKind::Hls, "HLS (.m3u8)"),
        (WebStreamKind::Mjpeg, "MJPEG"),
        (WebStreamKind::Webrtc, "WebRTC (WHEP)"),
        (WebStreamKind::File, tr!("Video file (MP4, WebM)")),
    ]
}

pub enum Done {
    Saved(String),
    Deleted,
    Canceled,
}

/// Id and name; none: not looked up yet.
type Devices = Arc<Mutex<Option<Vec<(String, String)>>>>;

pub struct Form {
    draft: Stream,
    devices: Devices,
    looked: Option<Instant>,
}

impl Form {
    pub fn new(draft: Stream) -> Self {
        Self {
            draft,
            devices: Arc::default(),
            looked: None,
        }
    }

    /// `submit`: the button that saves it.
    pub fn ui(&mut self, ui: &mut egui::Ui, kept: &mut Streams, submit: &str, cancel: bool) -> Option<Done> {
        ui.set_max_width(WIDTH.min(ui.available_width()));
        ui.spacing_mut().item_spacing.y = 3.0;
        self.kinds(ui);
        let mut enter = match self.draft.kind {
            Kind::Rtsp | Kind::Web => self.address(ui),
            Kind::Udp => self.port(ui),
            Kind::Device => {
                self.device(ui);
                false
            }
        };
        let hint = self.draft.source_name();
        enter |= field(ui, tr!("a video stream's name" => "Name"), &mut self.draft.name, &hint, false);
        ui.add_space(10.0);
        let mut done = None;
        ui.horizontal(|ui| {
            let ready = self.draft.has_source();
            let pressed = ui.add_enabled_ui(ready, |ui| primary(ui, submit)).inner.clicked();
            if ready && (pressed || enter) {
                self.draft.name = self.draft.name.trim().into();
                kept.save(self.draft.clone());
                done = Some(Done::Saved(self.draft.id.clone()));
            }
            if cancel && ui.button(tr!("Cancel")).clicked() {
                done = Some(Done::Canceled);
            }
            if kept.get(&self.draft.id).is_some() {
                let delete = Risky::new("delete", &self.draft.id, tr!("Delete")).question(tr!("Delete it?"));
                if delete.ui(ui, tr!("Delete this stream: the panels and HUDs that show it show none")) {
                    kept.delete(&self.draft.id);
                    done = Some(Done::Deleted);
                }
            }
        });
        done
    }

    /// One row of buttons, the chosen one in the accent color.
    fn kinds(&mut self, ui: &mut egui::Ui) {
        let t = theme::of(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(-1.0, 4.0);
            for k in Kind::ALL {
                let on = self.draft.kind == k;
                let mut text = RichText::new(k.label());
                if on {
                    text = text.font(theme::bold(t.font_size)).color(if t.light { Color32::WHITE } else { Color32::BLACK });
                }
                let fill = if on { t.accent } else { Color32::TRANSPARENT };
                // As wide with bold text as without.
                let bold = ui.painter().layout_no_wrap(k.label().into(), theme::bold(t.font_size), t.text);
                let button = egui::Button::new(text).fill(fill).stroke(Stroke::new(1.0, t.border)).corner_radius(0.0);
                if ui.add(button.min_size(vec2(bold.size().x + 20.0, 24.0))).clicked() {
                    self.draft.kind = k;
                }
            }
        });
    }

    fn address(&mut self, ui: &mut egui::Ui) -> bool {
        let d = &mut self.draft;
        let mut enter;
        let (username, password) = if d.kind == Kind::Rtsp {
            let r = &mut d.rtsp;
            enter = field(ui, tr!("Address"), &mut r.url, "rtsp://192.168.144.25:8554/main.264", false);
            label(ui, tr!("Transport"));
            let name = |t| if t == RtspTransport::Tcp { "TCP" } else { "UDP" };
            wide_list(ui, "transport", name(r.transport), |ui| {
                for t in [RtspTransport::Tcp, RtspTransport::Udp] {
                    ui.selectable_value(&mut r.transport, t, name(t));
                }
            });
            (&mut r.username, &mut r.password)
        } else {
            let w = &mut d.web;
            enter = field(ui, tr!("Address"), &mut w.url, "http://192.168.1.10:8888/camera/index.m3u8", false);
            label(ui, tr!("Kind of stream"));
            let (kinds, find_out) = (web_streams(), tr!("Find out from the address"));
            let now = kinds.iter().find(|(k, _)| Some(*k) == w.stream).map_or(find_out, |(_, name)| name);
            wide_list(ui, "web", now, |ui| {
                ui.selectable_value(&mut w.stream, None, find_out);
                for (k, name) in kinds {
                    ui.selectable_value(&mut w.stream, Some(k), name);
                }
            });
            (&mut w.username, &mut w.password)
        };
        ui.columns(2, |c| {
            let [left, right] = c else { return };
            enter |= field(left, tr!("User name (if needed)"), username, "", false);
            enter |= field(right, tr!("Password"), password, "", true);
        });
        enter
    }

    fn port(&mut self, ui: &mut egui::Ui) -> bool {
        let port = &mut self.draft.udp.port;
        let mut text = if *port == 0 { String::new() } else { port.to_string() };
        let enter = field(ui, tr!("Port"), &mut text, "", false);
        // What can't be a port isn't taken: the field keeps what it had.
        if text.is_empty() {
            *port = 0;
        } else if let Ok(n) = text.trim().parse() {
            *port = n;
        }
        muted(
            ui,
            tr!("MCS listens on this port. Set the camera or companion computer to send RTP video (H.264 or H.265) to this PC's address."),
        );
        enter
    }

    fn device(&mut self, ui: &mut egui::Ui) {
        if self.looked.is_none_or(|at| at.elapsed() >= LOOK) {
            self.looked = Some(Instant::now());
            let (to, ctx) = (self.devices.clone(), ui.ctx().clone());
            // Drivers can take a while to answer.
            let _ = std::thread::Builder::new().name("video-devices".into()).spawn(move || {
                let found = Some(mf::devices());
                let mut to = to.lock().unwrap_or_else(PoisonError::into_inner);
                if *to != found {
                    *to = found;
                    drop(to);
                    ctx.request_repaint();
                }
            });
        }
        ui.ctx().request_repaint_after(LOOK);
        let devices = self.devices.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let known = devices.as_deref().unwrap_or_default();
        let d = &mut self.draft;
        label(ui, tr!("Device"));
        let there = known.iter().any(|(id, name)| is_device(&d.device, id, name));
        let now = match () {
            () if d.device.id.is_empty() => tr!("Choose a device").into(),
            () if there || devices.is_none() => d.device.label.clone(),
            () => tr!("{label} (not connected)", label = d.device.label),
        };
        wide_list(ui, "device", &now, |ui| {
            for (id, name) in known {
                if ui.selectable_label(is_device(&d.device, id, name), name).clicked() {
                    (d.device.id, d.device.label) = (id.clone(), name.clone());
                }
            }
        });
        if devices.is_some_and(|d| d.is_empty()) {
            muted(ui, tr!("No capture device found. Plug one in: it is listed as soon as this computer knows it."));
        }
    }
}

fn label(ui: &mut egui::Ui, text: &str) {
    ui.add_space(7.0);
    ui.label(text);
}

fn muted(ui: &mut egui::Ui, text: &str) {
    let t = theme::of(ui.ctx());
    ui.add_space(4.0);
    ui.label(RichText::new(text).size(t.font_size - 1.0).color(t.text_muted));
}

fn wide_list(ui: &mut egui::Ui, id: &str, now: &str, list: impl FnOnce(&mut egui::Ui)) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(now)
        .width(ui.available_width())
        .truncate()
        .show_ui(ui, list);
}

/// A label over its box; true when Enter was pressed in it.
fn field(ui: &mut egui::Ui, name: &str, text: &mut String, hint: &str, secret: bool) -> bool {
    label(ui, name);
    let edit = TextEdit::singleline(text).hint_text(hint).password(secret).desired_width(f32::INFINITY);
    let r = ui.add(edit);
    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// The device chosen. The earlier app gave devices other ids, and names with more behind them.
pub fn is_device(chosen: &Device, id: &str, name: &str) -> bool {
    let hashed = chosen.id.len() == 64 && chosen.id.bytes().all(|b| b.is_ascii_hexdigit());
    chosen.id == id || hashed && !name.is_empty() && (chosen.label == name || chosen.label.starts_with(&format!("{name} (")))
}

/// SETTINGS > Video streams (src/system/VideoStreams.tsx).
#[derive(Default)]
pub struct Page {
    /// The one being edited.
    form: Option<Form>,
}

impl Page {
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let mut kept = STREAMS.get();
        let before = kept.clone();
        page(ui, &mut kept, &mut self.form);
        if kept != before {
            STREAMS.set(&kept);
        }
    }
}

fn page(ui: &mut egui::Ui, kept: &mut Streams, form: &mut Option<Form>) {
    let t = theme::of(ui.ctx());
    ui.label(
        RichText::new(tr!(
            "Set a camera up once, then pick it by name: in a Video panel, or behind the HUD (right-click the HUD's tab)."
        ))
        .color(t.text_muted),
    );
    ui.add_space(6.0);
    if !kept.0.is_empty() {
        let edited = form.as_ref().map(|f| f.draft.id.clone());
        egui::Grid::new("streams").num_columns(4).spacing([18.0, 6.0]).striped(true).show(ui, |ui| {
            for h in [
                tr!("a video stream's name" => "Name"),
                tr!("Kind of source"),
                tr!("where a video stream comes from" => "Source"),
                "",
            ] {
                ui.label(RichText::new(h).font(theme::semibold(12.0)).color(t.text_muted));
            }
            ui.end_row();
            for s in &kept.0 {
                let on = edited.as_ref() == Some(&s.id);
                let text = |text: String| if on { RichText::new(text).color(t.accent) } else { RichText::new(text) };
                ui.label(text(s.shown_name()));
                ui.label(text(s.kind.label().into()));
                ui.label(text(s.source_name()));
                if ui.button(tr!("Edit")).clicked() {
                    *form = Some(Form::new(s.clone()));
                }
                ui.end_row();
            }
        });
        ui.add_space(8.0);
    }
    match form {
        Some(f) => {
            if f.ui(ui, kept, tr!("Save"), true).is_some() {
                *form = None;
            }
        }
        None => {
            if ui.button(tr!("Add a stream")).clicked() {
                *form = Some(Form::new(Stream::new()));
            }
        }
    }
}
