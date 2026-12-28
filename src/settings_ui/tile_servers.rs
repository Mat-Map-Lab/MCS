//! SETTINGS > Online services, "Your tile servers" (src/system/TileServersEditor.tsx): each becomes
//! a map type or an overlay. They are added and removed, never edited (map_ui/servers.rs).

use eframe::egui::{CollapsingHeader, ComboBox, DragValue, Grid, RichText, TextEdit, Ui};
use mcs_map::frame_loop::TimeFormat;
use mcs_ui::tr;

use crate::data_dir;
use crate::map_ui::servers::{self, DEFAULT_LOOP, Server, ServerKind};
use crate::setup_screen::{Level, note, status};
use crate::theme;

#[derive(Default)]
pub struct TileServers {
    /// The form, while one is being added.
    draft: Option<Server>,
    error: Option<String>,
}

fn time_format(f: TimeFormat) -> &'static str {
    match f {
        TimeFormat::Iso => "ISO 8601 (2026-12-05T03:40:00Z)",
        TimeFormat::Compact => "YYYYMMDDHHmm (202612050340)",
        TimeFormat::UnixSeconds => tr!("Unix seconds (1796442000)"),
        TimeFormat::UnixMs => tr!("Unix milliseconds (1796442000000)"),
    }
}

impl TileServers {
    pub fn ui(&mut self, ui: &mut Ui) {
        note(
            ui,
            tr!(
                "Map imagery from any tile server you may use (your organization's, or one on your own network): a source of the kind of map you choose on every map, cached for offline use like the others, or an overlay. Make sure the server's terms allow this use."
            ),
        );
        ui.add_space(4.0);
        let all = servers::in_use();
        for s in all.iter() {
            ui.push_id(&s.id, |ui| {
                if row(ui, s) {
                    self.save(all.iter().filter(|o| o.id != s.id).cloned().collect());
                }
            });
        }
        let Some(d) = &mut self.draft else {
            if ui.button(tr!("Add a tile server…")).clicked() {
                self.draft = Some(Server::new("", "", ServerKind::Satellite, ""));
                self.error = None;
            }
            self.said(ui);
            return;
        };
        form(ui, d);
        let (add, cancel) = ui
            .horizontal(|ui| (ui.button(tr!("Add server")).clicked(), ui.button(tr!("Cancel")).clicked()))
            .inner;
        if add {
            let mut new = d.clone();
            new.name = new.name.trim().into();
            if new.name.is_empty() {
                self.error = Some(tr!("Give the server a name.").into());
            } else {
                new.id = servers::new_id(&new.name, &all);
                (new.url, new.attribution) = (new.url.trim().into(), new.attribution.trim().into());
                new.overlay &= new.kind.map().is_some();
                new.frame_loop = new.frame_loop.filter(|_| new.kind == ServerKind::OverlayLoop);
                if self.save(all.iter().cloned().chain([new]).collect()) {
                    self.draft = None;
                }
            }
        }
        if cancel {
            (self.draft, self.error) = (None, None);
        }
        self.said(ui);
    }

    fn save(&mut self, list: Vec<Server>) -> bool {
        self.error = servers::save(&data_dir::stores().0, list).err();
        self.error.is_none()
    }

    fn said(&self, ui: &mut Ui) {
        if let Some(e) = &self.error {
            status(ui, Level::Warn, e);
        }
    }
}

/// True: remove it.
fn row(ui: &mut Ui, s: &Server) -> bool {
    let t = theme::of(ui.ctx());
    let small = |s: String| RichText::new(s).size(11.0).color(t.text_muted);
    let mut remove = false;
    ui.horizontal(|ui| {
        remove = ui.button(tr!("Remove")).clicked();
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&s.name).font(theme::bold(t.font_size)));
                let mut about = format!("· {}", s.kind.label());
                if s.overlay {
                    about = format!("{about} {}", tr!("(over satellite)"));
                }
                if let Some(l) = &s.frame_loop {
                    let loops = tr!(
                        "({frames} frames, {step} min apart, {delay} min delay)",
                        frames = l.frames,
                        step = l.step_minutes,
                        delay = l.delay_minutes
                    );
                    about = format!("{about} {loops}");
                }
                ui.label(small(format!("{about} · {}", tr!("to level {level}", level = s.max_zoom))));
            });
            ui.label(small(s.url.clone()));
            if !s.attribution.is_empty() {
                ui.label(small(s.attribution.clone()));
            }
        });
    });
    ui.add_space(4.0);
    remove
}

fn form(ui: &mut Ui, d: &mut Server) {
    Grid::new("tile server").num_columns(2).show(ui, |ui| {
        ui.label(tr!("Name"));
        ui.add(TextEdit::singleline(&mut d.name).desired_width(220.0));
        ui.end_row();
        let hint = tr!("Which map menu it is listed under (its name is the source), or an overlay: in the maps' overlay menu");
        ui.label(tr!("kind of map" => "Kind")).on_hover_text(hint);
        let list = ComboBox::from_id_salt("kind").width(180.0).selected_text(d.kind.label());
        let list = list.show_ui(ui, |ui| {
            for k in ServerKind::ALL {
                ui.selectable_value(&mut d.kind, k, k.label());
            }
        });
        list.response.on_hover_text(hint);
        ui.end_row();
        ui.label(tr!("Address"));
        ui.vertical(|ui| {
            let hint = "https://tiles.example.org/{z}/{x}/{y}.png";
            ui.add(TextEdit::singleline(&mut d.url).hint_text(hint).desired_width(440.0));
            CollapsingHeader::new(tr!("What the address may hold")).show(ui, |ui| {
                note(
                    ui,
                    &tr!(
                        "{z}, {x} and {y} (or {quadkey}, or {bbox}: the tile's box in web mercator, for WMS-style servers); {s} becomes a, b or c. An Overlay (loop) server has time-stamped frames: its address holds {time}, and the maps loop its last frames like the radar (kept in memory only, never cached).",
                        z = "{z}",
                        x = "{x}",
                        y = "{y}",
                        quadkey = "{quadkey}",
                        bbox = "{bbox}",
                        s = "{s}",
                        time = "{time}"
                    ),
                );
            });
        });
        ui.end_row();
        ui.label(tr!("Attribution"));
        let hint = tr!("Shown on the map, e.g. © Example Imagery");
        ui.add(TextEdit::singleline(&mut d.attribution).hint_text(hint).desired_width(440.0));
        ui.end_row();
        let hint = tr!("The highest tile level the server has; maps enlarge it beyond");
        ui.label(tr!("Max level")).on_hover_text(hint);
        ui.horizontal(|ui| {
            ui.add(DragValue::new(&mut d.max_zoom).range(1..=22)).on_hover_text(hint);
            if d.kind.map().is_some() {
                let hint = tr!("A see-through layer (labels, charts) drawn over the open satellite imagery");
                ui.checkbox(&mut d.overlay, tr!("Over satellite")).on_hover_text(hint);
            }
        });
        ui.end_row();
        if d.kind != ServerKind::OverlayLoop {
            return;
        }
        let l = d.frame_loop.get_or_insert(DEFAULT_LOOP);
        let hint = tr!("How the server writes a frame's time where {time} is in the address (UTC)", time = "{time}");
        ui.label(tr!("tile server: how a frame's time is written" => "Time")).on_hover_text(&hint);
        let list = ComboBox::from_id_salt("time").width(260.0).selected_text(time_format(l.time_format));
        let list = list.show_ui(ui, |ui| {
            for f in [TimeFormat::Iso, TimeFormat::Compact, TimeFormat::UnixSeconds, TimeFormat::UnixMs] {
                ui.selectable_value(&mut l.time_format, f, time_format(f));
            }
        });
        list.response.on_hover_text(hint);
        ui.end_row();
        let hint = tr!("Minutes between frames (frames fall on this step from midnight UTC)");
        ui.label(tr!("tile server: minutes between frames" => "Every")).on_hover_text(hint);
        ui.add(DragValue::new(&mut l.step_minutes).range(1..=1440).suffix(" min")).on_hover_text(hint);
        ui.end_row();
        let hint = tr!("How many frames the loop shows (2 to 48)");
        ui.label(tr!("tile server: how many frames" => "Frames")).on_hover_text(hint);
        ui.add(DragValue::new(&mut l.frames).range(2..=48)).on_hover_text(hint);
        ui.end_row();
        let hint = tr!("How long after a frame's time the server has it: the newest frame asked for is at least this old");
        ui.label(tr!("tile server: minutes until a frame is there" => "Delay")).on_hover_text(hint);
        ui.add(DragValue::new(&mut l.delay_minutes).range(0..=1440).suffix(" min")).on_hover_text(hint);
        ui.end_row();
    });
}
