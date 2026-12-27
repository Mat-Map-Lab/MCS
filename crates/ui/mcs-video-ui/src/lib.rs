//! Video: the user's streams, what plays them, and the Video panel (src/panels/video/).

mod form;
#[cfg(windows)]
mod mf;
#[cfg(not(windows))]
#[path = "no_mf.rs"]
mod mf;
mod play;
mod player;
mod source;
#[cfg(all(test, windows))]
mod tests;

use mcs_ui::tr;
use std::collections::HashMap;

use egui::{Color32, Rect, RichText, Vec2, vec2};
use egui_wgpu::RenderState;
use mcs_video::{VideoEnd, VideoEndReason};
use serde::{Deserialize, Serialize};

pub use form::{Form, Page};
use mcs_platform::settings::Key;
use mcs_ui::theme;
use mcs_ui::theme::primary;
pub use player::{File, Players, Shown, State};
pub use source::{Kind, STREAMS, Stream, Streams};

/// A decoded picture: four bytes a pixel, no gaps between its lines.
pub struct Picture {
    pub size: [usize; 2],
    pub bytes: Vec<u8>,
    /// Blue first, as Windows' decoders have it.
    pub bgra: bool,
}

/// How the frames of a stream are encoded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Codec {
    H264,
    H265,
    Vp8,
    Vp9,
    Av1,
}

impl Codec {
    /// From WebCodecs' name for it.
    fn of(name: &str) -> Option<Self> {
        Some(match name.split('.').next()? {
            "avc1" | "avc3" => Self::H264,
            "hvc1" | "hev1" => Self::H265,
            "vp8" => Self::Vp8,
            "vp09" => Self::Vp9,
            "av01" => Self::Av1,
            _ => return None,
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::H265 => "H.265",
            Self::Vp8 => "VP8",
            Self::Vp9 => "VP9",
            Self::Av1 => "AV1",
        }
    }
}

fn lost(message: impl Into<String>) -> VideoEnd {
    VideoEnd {
        reason: VideoEndReason::Lost,
        message: message.into(),
    }
}

fn unsupported(message: impl Into<String>) -> VideoEnd {
    VideoEnd {
        reason: VideoEndReason::Unsupported,
        message: message.into(),
    }
}

/// What a Video panel shows, each copy its own.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Shows {
    /// The stream's id; one not in the list: none chosen.
    stream: String,
    /// It plays whenever the panel is shown.
    on: bool,
}

const SHOWS: Key<Shows> = Key::new("video.panel.v1", Shows::default);

pub fn status_text(s: &State) -> &'static str {
    match s {
        State::Connecting => tr!("Connecting…"),
        State::Playing => tr!("video" => "Live"),
        State::Ended { again: true, .. } => tr!("No video: trying again"),
        State::Ended { .. } => tr!("No video"),
    }
}

/// The whole picture inside `area`, or (`crop`) filling it, its edges cut off: where to draw it, and
/// which part of it.
pub fn placed(area: Rect, size: [usize; 2], crop: bool) -> (Rect, Rect) {
    let all = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    let size = vec2(size[0].max(1) as f32, size[1].max(1) as f32);
    let (x, y) = (area.width() / size.x, area.height() / size.y);
    if crop {
        let part = area.size() / (size * x.max(y));
        (area, Rect::from_center_size(all.center(), part))
    } else {
        (Rect::from_center_size(area.center(), size * x.min(y)), all)
    }
}

/// The Video panel: a stream's picture with a bar over it, or the form of one.
#[derive(Default)]
struct VideoPanel {
    form: Option<Form>,
}

/// What a panel reads and may change.
struct Kept {
    streams: Streams,
    shows: Shows,
}

impl Kept {
    fn stream(&self) -> Option<&Stream> {
        self.streams.get(&self.shows.stream)
    }

    fn show(&mut self, id: &str) {
        self.shows = Shows { stream: id.into(), on: true };
    }
}

/// Every Video panel's, and the players they share.
pub struct Videos {
    pub players: Players,
    panels: HashMap<String, VideoPanel>,
}

impl Videos {
    /// `local`: UDP video from this PC only (trial runs).
    pub fn new(gpu: Option<RenderState>, local: bool) -> Self {
        Self {
            players: Players::new(gpu, local),
            panels: HashMap::new(),
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, copy: &str) {
        let mut kept = Kept {
            streams: STREAMS.get(),
            shows: SHOWS.get_at(copy),
        };
        let (streams, shows) = (kept.streams.clone(), kept.shows.clone());
        self.panels.entry(copy.into()).or_default().ui(ui, &mut self.players, &mut kept);
        if kept.streams != streams {
            STREAMS.set(&kept.streams);
        }
        if kept.shows != shows {
            SHOWS.at(copy).set(&kept.shows);
        }
    }

    /// Those that are open; the others' forms are gone.
    pub fn keep(&mut self, open: impl Fn(&str) -> bool) {
        self.panels.retain(|copy, _| open(copy));
    }
}

impl VideoPanel {
    pub fn ui(&mut self, ui: &mut egui::Ui, players: &mut Players, kept: &mut Kept) {
        // The first one's form, when there is none to show.
        if kept.streams.0.is_empty() && self.form.is_none() {
            self.form = Some(Form::new(Stream::new()));
        }
        let Some(form) = &mut self.form else { return self.stage(ui, players, kept) };
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::of(ui.ctx()).bg_panel);
        let cancel = !kept.streams.0.is_empty();
        let mut done = None;
        egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| done = form.ui(ui, &mut kept.streams, tr!("Watch"), cancel));
        });
        let Some(done) = done else { return };
        self.form = None;
        if let form::Done::Saved(id) = done {
            // The same source again: the user wants it tried now.
            players.retry(&id);
            kept.show(&id);
        }
    }

    fn stage(&mut self, ui: &mut egui::Ui, players: &mut Players, kept: &mut Kept) {
        const TEXT: Color32 = Color32::from_gray(0xee);
        let area = ui.max_rect();
        // Black in every theme, like a screen.
        ui.painter().rect_filled(area, 0.0, Color32::BLACK);
        let stream = kept.stream().cloned();
        let shown = stream.as_ref().filter(|_| kept.shows.on).map(|s| players.watch(ui.ctx(), s));
        let picture = shown.as_ref().and_then(|s| s.picture);
        if let Some((id, size)) = picture {
            let (to, part) = placed(area, size, false);
            ui.painter().image(id, to, part, Color32::WHITE);
        } else {
            let inside = Rect::from_center_size(area.center(), vec2((area.width() - 24.0).max(40.0), 110.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(inside), |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let Some(s) = &stream else {
                        ui.label(RichText::new(tr!("Choose a stream above.")).color(TEXT));
                        return;
                    };
                    let status = shown.as_ref().map_or(tr!("video" => "Stopped"), |s| status_text(&s.state));
                    let bold = theme::bold(theme::of(ui.ctx()).font_size);
                    ui.label(RichText::new(status).font(bold).color(TEXT));
                    if let Some(State::Ended { end, .. }) = shown.as_ref().map(|s| &s.state) {
                        ui.label(RichText::new(&end.message).color(TEXT));
                        if ui.button(tr!("Try again now")).clicked() {
                            players.retry(&s.id);
                        }
                    }
                    if !kept.shows.on && primary(ui, tr!("Watch")).clicked() {
                        kept.shows.on = true;
                    }
                });
            });
        }
        if let (Some(s), Some(file)) = (&stream, shown.and_then(|s| s.file)) {
            file_bar(ui, area, players, &s.id, file);
        }
        self.bar(ui, area, kept, stream, picture.is_some());
    }

    /// Over the picture's top edge: on hover while it plays, always while there is no picture.
    fn bar(&mut self, ui: &mut egui::Ui, area: Rect, kept: &mut Kept, stream: Option<Stream>, playing: bool) {
        let list = ui.scope_id().with("list");
        let open: bool = ui.data(|d| d.get_temp(list)).unwrap_or(false);
        let rect = area.with_max_y(area.top() + 32.0);
        let see = ui.ctx().animate_bool(list, !playing || open || ui.rect_contains_pointer(area));
        if see == 0.0 {
            return;
        }
        ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(166).gamma_multiply(see));
        let place = egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(6.0, 4.0)))
            .layout(egui::Layout::right_to_left(egui::Align::Center));
        ui.scope_builder(place, |ui| {
            ui.set_opacity(see);
            if let Some(s) = &stream {
                if ui.button(tr!("Edit")).clicked() {
                    self.form = Some(Form::new(s.clone()));
                }
                if kept.shows.on && ui.button(tr!("Stop")).clicked() {
                    kept.shows.on = false;
                }
            }
            let name = stream.as_ref().map_or(tr!("Choose a stream").into(), Stream::shown_name);
            let r = egui::ComboBox::from_id_salt("stream")
                .selected_text(name)
                .width(ui.available_width())
                .truncate()
                .show_ui(ui, |ui| {
                    for s in kept.streams.0.clone() {
                        if ui.selectable_label(s.id == kept.shows.stream, s.shown_name()).clicked() {
                            kept.show(&s.id);
                        }
                    }
                    if ui.selectable_label(false, tr!("Add a stream…")).clicked() {
                        self.form = Some(Form::new(Stream::new()));
                    }
                });
            ui.data_mut(|d| d.insert_temp(list, r.inner.is_some()));
        });
    }
}

/// A video file's buttons, along the bottom.
fn file_bar(ui: &mut egui::Ui, area: Rect, players: &Players, id: &str, file: File) {
    let see = ui.ctx().animate_bool(ui.scope_id().with("file"), file.paused || ui.rect_contains_pointer(area));
    if see == 0.0 {
        return;
    }
    let rect = area.with_min_y(area.bottom() - 32.0);
    ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(166).gamma_multiply(see));
    let place = egui::UiBuilder::new()
        .max_rect(rect.shrink2(vec2(6.0, 4.0)))
        .layout(egui::Layout::left_to_right(egui::Align::Center));
    ui.scope_builder(place, |ui| {
        ui.set_opacity(see);
        let button = egui::Button::new(if file.paused { "▶" } else { "⏸" }).min_size(Vec2::new(30.0, 24.0));
        if ui.add(button).on_hover_text(if file.paused { tr!("Play") } else { tr!("Pause") }).clicked() {
            players.pause(id, !file.paused);
        }
        let time = |s: f64| format!("{}:{:02}", s as u64 / 60, s as u64 % 60);
        let text = format!("{} / {}", time(file.at), time(file.length));
        ui.add_sized([90.0, 24.0], egui::Label::new(RichText::new(text).color(Color32::from_gray(0xee))));
        let mut at = file.at;
        ui.spacing_mut().slider_width = (ui.available_width() - 8.0).max(20.0);
        if ui.add(egui::Slider::new(&mut at, 0.0..=file.length.max(0.1)).show_value(false)).changed() {
            players.seek(id, at);
        }
    });
}
