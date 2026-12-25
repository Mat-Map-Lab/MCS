//! What a map draws of its own, each shown or hidden in the Layers panel (src/panels/map/
//! dataLayers.ts). The setting lists the hidden ones, so a layer added later starts shown; one
//! that starts hidden is listed as "+id" once switched on.

use eframe::egui::{Color32, Ui, vec2};

use super::{guided, vehicles};
use crate::settings::Key;

/// Of a Flight Map, and of a Mission Map.
pub const HIDDEN: [Key<Vec<String>>; 2] = [Key::new("omniMap.flightHidden", Vec::new), Key::new("omniMap.planHidden", Vec::new)];
/// How many points of a vehicle's track are kept.
pub const TRACK_LENGTH: Key<usize> = Key::new("map.trackLength", || 500);
const LENGTHS: [usize; 8] = [50, 200, 500, 1000, 2000, 5000, 10_000, 20_000];

pub struct Layer {
    pub id: &'static str,
    pub label: &'static str,
    pub color: Option<Color32>,
    pub hint: &'static str,
    /// Hidden until switched on.
    pub off: bool,
}

const fn layer(id: &'static str, label: &'static str, color: Option<Color32>, hint: &'static str) -> Layer {
    Layer {
        id,
        label,
        color,
        hint,
        off: false,
    }
}

pub const TRACK: Layer = layer("track", "Track", Some(vehicles::TRACK), "Where the vehicle has flown");
pub const HEADING: Layer = layer("heading", "Heading", Some(vehicles::HEADING), "A line ahead of the vehicle's nose");
pub const BEARING: Layer = layer(
    "bearing",
    "Target bearing",
    Some(vehicles::BEARING),
    "A line toward the waypoint or point the vehicle is flying to (while armed)",
);
pub const GUIDED: Layer = layer(
    "guided",
    "Fly To Here point",
    Some(guided::GREEN),
    "Where the vehicle was sent with Fly To Here, while it is in Guided",
);

impl Layer {
    /// `list`: the map's setting.
    pub fn shown(&self, list: &[String]) -> bool {
        if self.off {
            list.iter().any(|x| x.strip_prefix('+') == Some(self.id))
        } else {
            list.iter().all(|x| x != self.id)
        }
    }

    pub fn show(&self, list: &mut Vec<String>, show: bool) {
        list.retain(|x| x.strip_prefix('+').unwrap_or(x) != self.id);
        match (self.off, show) {
            (true, true) => list.push(format!("+{}", self.id)),
            (false, false) => list.push(self.id.into()),
            _ => {}
        }
    }

    /// Its switch, with the color it is drawn in.
    pub fn ui(&self, ui: &mut Ui, list: &mut Vec<String>) {
        ui.horizontal(|ui| {
            let mut on = self.shown(list);
            if ui.checkbox(&mut on, self.label).on_hover_text(self.hint).changed() {
                self.show(list, on);
            }
            if let Some(c) = self.color {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 14.0), eframe::egui::Sense::hover());
                ui.painter().hline(r.x_range(), r.center().y, eframe::egui::Stroke::new(3.0, c));
            }
        });
    }
}

pub fn track_length(ui: &mut Ui) {
    let mut n = TRACK_LENGTH.get();
    eframe::egui::ComboBox::from_id_salt("track length")
        .selected_text(format!("{n} pts"))
        .width(90.0)
        .show_ui(ui, |ui| {
            for l in LENGTHS {
                if ui.selectable_value(&mut n, l, format!("{l} pts")).clicked() {
                    TRACK_LENGTH.set(&l);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_and_hidden_as_the_app_saves_it() {
        let off = Layer {
            off: true,
            ..layer("x", "X", None, "")
        };
        let on = layer("y", "Y", None, "");
        let mut list = Vec::new();
        assert!(on.shown(&list) && !off.shown(&list));
        off.show(&mut list, true);
        on.show(&mut list, false);
        assert_eq!(list, ["+x", "y"]);
        assert!(!on.shown(&list) && off.shown(&list));
        off.show(&mut list, false);
        on.show(&mut list, true);
        assert_eq!(list, [""; 0]);
    }
}
