//! What a HUD is drawn over (src/panels/hud/hudBackground.ts, src/panels/video/HudVideo.tsx): its own
//! horizon, the terrain ahead (Synthetic Vision) or one of the user's video streams. Each HUD has its own, chosen in its tab's menu.

use egui::{self, Button, Id, RichText, Ui};
use mcs_ui::tr;

use mcs_platform as platform;
use mcs_platform::settings::Key;
use mcs_ui::theme;

const BACKGROUND: Key<String> = Key::new("hud.background", || HORIZON.into());
const HORIZON: &str = "horizon";
const SYNTHETIC: &str = "synthetic";

/// The terrain ahead of the vehicle: drawn by the maps.
pub fn is_synthetic(copy: &str) -> bool {
    BACKGROUND.get_at(copy) == SYNTHETIC
}

/// Every HUD that had it is over its own horizon again (the recovery page).
pub fn no_synthetic() {
    let on = |(k, v): (String, serde_json::Value)| {
        let mine = k.split_once('@').map_or(k.as_str(), |n| n.0) == BACKGROUND.name;
        (mine && v.as_str() == Some(SYNTHETIC)).then_some((k, None))
    };
    platform::settings::put_all(platform::settings::all().into_iter().filter_map(on));
}

#[cfg(not(target_arch = "wasm32"))]
pub use picture::over_video;

#[cfg(not(target_arch = "wasm32"))]
mod picture {
    use egui::{self, Align2, Color32, Frame, Margin, Rect, RichText, Sense, Ui, UiBuilder, vec2};
    use mcs_vehicle::vehicle::VehicleState;

    use super::BACKGROUND;
    use crate::Hud;
    use mcs_pages::messages::Message;
    use mcs_pages::registry::Panel;
    use mcs_pages::screen::Place;
    use mcs_platform::settings::Key;
    use mcs_ui::icons;
    use mcs_video_ui::{self as video, Players, STREAMS, State, Stream, Streams};

    /// The picture fills the HUD, its edges cut off; else the whole picture shows.
    const CROP: Key<bool> = Key::new("hud.videoCrop", || true);
    /// A stream's: this and its id.
    pub const VIDEO: &str = "video:";

    /// None: a stream that was deleted, or is on another PC, or no stream's.
    pub fn stream_of(value: &str, streams: &Streams) -> Option<Stream> {
        streams.get(value.strip_prefix(VIDEO)?).cloned()
    }

    /// The HUD over its video; false when it isn't to be over one. Without a picture the HUD has its
    /// own horizon, and a note says why: the attitude is always in view.
    pub fn over_video(hud: &Hud, players: &mut Players, ui: &mut Ui, at: &Place, v: Option<&VehicleState>, message: Option<&Message>) -> Option<Option<Panel>> {
        let stream = stream_of(&BACKGROUND.get_at(&at.copy), &STREAMS.get())?;
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        hud.at(ui, at, rect);
        let shown = players.watch(ui.ctx(), &stream);
        let crop = CROP.get_at(&at.copy);
        if let Some((id, size)) = shown.picture {
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 0.0, Color32::BLACK);
            let (to, part) = video::placed(rect, size, crop);
            p.image(id, to, part, Color32::WHITE);
        }
        let clicked = hud.over_picture(ui, rect, &at.copy, v, message, shown.picture.is_some());
        if shown.picture.is_none() {
            note(ui, rect, players, &stream, &shown.state);
        }
        // Where Synthetic Vision has its Layers button, and looking the same.
        let corner = Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(29.0, 29.0));
        ui.scope_builder(UiBuilder::new().max_rect(corner), |ui| {
            ui.spacing_mut().interact_size = corner.size();
            let hint = mcs_ui::tr!("Crop to fill: the video fills the HUD, its edges cut off. Off: the whole picture.");
            if icons::view(ui, icons::CROP, mcs_ui::tr!("Crop to fill"), crop, hint) {
                CROP.at(&at.copy).set(&!crop);
            }
        });
        Some(clicked)
    }

    fn note(ui: &mut Ui, rect: Rect, players: &Players, stream: &Stream, state: &State) {
        let text = format!("{}: {}", stream.shown_name(), video::status_text(state));
        let size = 12.0;
        let color = Color32::from_gray(0xee);
        let retry = matches!(state, State::Ended { again: false, .. });
        const BUTTON: f32 = 104.0;
        let most = rect.width() * 0.9 - 16.0 - if retry { BUTTON + 6.0 } else { 0.0 };
        let wide = ui.painter().layout_no_wrap(text.clone(), egui::FontId::proportional(size), color).size().x;
        let wide = wide.min(most.max(20.0)) + 1.0;
        let high = if retry { 28.0 } else { 20.0 };
        let all = vec2(wide + 16.0 + if retry { BUTTON + 6.0 } else { 0.0 }, high);
        let at = Align2::CENTER_BOTTOM.anchor_size(rect.center_bottom() - vec2(0.0, rect.height() * 0.22), all);
        ui.scope_builder(UiBuilder::new().max_rect(at), |ui| {
            let frame = Frame::new().fill(Color32::from_black_alpha(166)).corner_radius(3.0);
            frame.inner_margin(Margin::symmetric(8, 2)).show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let label = egui::Label::new(RichText::new(text).size(size).color(color)).truncate();
                    let r = ui.add_sized(vec2(wide, high - 4.0), label);
                    if let State::Ended { end, .. } = state {
                        r.on_hover_text(&end.message);
                    }
                    let b = egui::Button::new(RichText::new(mcs_ui::tr!("Try again now")).size(size));
                    if retry && ui.add_sized(vec2(BUTTON, high - 4.0), b).clicked() {
                        players.retry(&stream.id);
                    }
                });
            });
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_stream_that_is_gone_is_the_horizon() {
            let s = Stream {
                id: "a1".into(),
                ..Default::default()
            };
            let all = Streams(vec![s]);
            assert!(stream_of("video:a1", &all).is_some());
            for v in ["video:b2", "horizon", "synthetic", "", "a1"] {
                assert!(stream_of(v, &all).is_none(), "{v}");
            }
        }
    }
}

/// What can be chosen: the value saved and its name.
fn choices() -> Vec<(String, String)> {
    #[allow(unused_mut)]
    let mut all = vec![
        (HORIZON.to_string(), tr!("Horizon").to_string()),
        (SYNTHETIC.to_string(), tr!("Synthetic Vision").to_string()),
    ];
    #[cfg(not(target_arch = "wasm32"))]
    {
        let streams = mcs_video_ui::STREAMS.get();
        all.extend(streams.0.iter().map(|s| (format!("{}{}", picture::VIDEO, s.id), s.shown_name())));
    }
    all
}

/// The HUD tab's own settings, in its menu.
pub fn menu(ui: &mut Ui, copy: &str) {
    crate::editor::presets::menu(ui, copy);
    ui.label(
        RichText::new(tr!("what the HUD is drawn over" => "Background"))
            .size(11.0)
            .color(theme::of(ui.ctx()).text_muted),
    );
    let all = choices();
    let saved = BACKGROUND.get_at(copy);
    let current = all.iter().position(|c| c.0 == saved).unwrap_or(0);
    for (i, (value, name)) in all.iter().enumerate() {
        if ui.add(Button::selectable(i == current, name)).clicked() {
            BACKGROUND.at(copy).set(value);
            ui.close();
        }
    }
    if platform::DESKTOP {
        let text = if all.iter().any(|c| c.0.starts_with("video:")) {
            tr!("Edit video streams…")
        } else {
            tr!("Add a video stream…")
        };
        if ui.button(text).clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(asked(), true));
            ui.close();
        }
    }
}

fn asked() -> Id {
    Id::unique("hud video streams")
}

/// SETTINGS > Video streams was asked for, once.
pub fn take_streams(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(asked())).unwrap_or(false)
}
