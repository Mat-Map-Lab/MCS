//! The "Map" part of every map's Layers panel (src/panels/map/baseMap.tsx, MapTypeControls): the
//! kind of map and whose it is, and what is laid over it.

use eframe::egui::{ComboBox, RichText, Slider, Ui};
use mcs_ui::tr;

use super::layers::{self, Swatch};
use super::overlays::{self, NONE};
use super::sources::{self, KIND_SOURCE, Kind};
use crate::map_view::MapView;
use crate::map_world::Offer;

impl MapView {
    /// `row`: a label and, right of it, what sets it.
    pub(crate) fn type_menu(&mut self, ui: &mut Ui, offer: &Offer, mut row: impl FnMut(&mut Ui, &str, &mut dyn FnMut(&mut Ui))) {
        let Some(now) = self.look.map_type.clone() else { return };
        let mut chosen: Option<String> = None;
        row(ui, tr!("layers panel: base map kind" => "Map"), &mut |ui| {
            let list = ComboBox::from_id_salt("map kind").width(ui.available_width()).selected_text(now.kind.label());
            let list = list.show_ui(ui, |ui| {
                let clicked = |k: &Kind| ui.selectable_label(*k == now.kind, k.label()).clicked();
                sources::kinds(&offer.types).filter(clicked).last()
            });
            list.response.on_hover_text(tr!("Base map"));
            if let Some(k) = list.inner.flatten() {
                chosen = sources::for_kind(k, &now, &offer.types, &KIND_SOURCE.get()).map(|t| t.id.to_string());
            }
        });
        let of_kind: Vec<_> = offer.types.iter().filter(|t| t.kind == now.kind).collect();
        row(ui, tr!("layers panel: map tile source" => "Source"), &mut |ui| {
            // Always there, so the rows after it never move.
            ui.add_enabled_ui(of_kind.len() > 1, |ui| {
                let list = ComboBox::from_id_salt("map source").width(ui.available_width()).truncate();
                let list = list.selected_text(&*now.source).show_ui(ui, |ui| {
                    for t in &of_kind {
                        if ui.selectable_label(t.id == now.id, &*t.source).clicked() {
                            chosen = Some(t.id.to_string());
                        }
                    }
                });
                let hint = tr!("Map source: {source}", source = now.source);
                list.response
                    .on_hover_text(&hint)
                    .on_disabled_hover_text(tr!("Map source: {source} (the only one for this base map)", source = now.source));
            });
        });
        if let Some(id) = chosen {
            if let Some(t) = offer.types.iter().find(|t| t.id == id) {
                let mut last = KIND_SOURCE.get();
                last.insert(t.kind.id().into(), id.clone());
                KIND_SOURCE.set(&last);
            }
            self.set_map_type(id);
            self.save();
            ui.ctx().request_repaint();
        }

        let mut choice = self.overlay_key().get();
        let was = choice.clone();
        let over = self.look.overlay.clone();
        row(ui, tr!("layers panel: map overlay" => "Overlay"), &mut |ui| {
            let shown = over.as_ref().map_or(tr!("No overlay"), |o| &o.label);
            let list = ComboBox::from_id_salt("map overlay").width(ui.available_width()).truncate();
            let list = list.selected_text(shown).show_ui(ui, |ui| {
                if ui.selectable_label(over.is_none(), tr!("No overlay")).clicked() {
                    choice.id = NONE.into();
                }
                let mut mine = false;
                for o in &offer.overlays {
                    if o.is_mine() && !std::mem::replace(&mut mine, true) {
                        ui.label(RichText::new(tr!("Your tile servers")).weak().size(11.0));
                    }
                    // The sectional map has the chart.
                    let on_chart = now.id == sources::SECTIONAL && o.id == overlays::SECTIONAL;
                    ui.add_enabled_ui(!on_chart, |ui| {
                        let on = over.as_ref().is_some_and(|c| c.id == o.id);
                        if ui.selectable_label(on, &*o.label).on_hover_text(&*o.about).clicked() {
                            choice.id = o.id.to_string();
                        }
                    });
                }
            });
            list.response.on_hover_text(match &over {
                Some(o) => tr!("Overlay: {overlayTitle}", overlayTitle = o.about),
                None => tr!("Lay terrain colors, a chart, weather radar or one of your overlay servers over this map").into(),
            });
        });
        row(ui, tr!("Opacity"), &mut |ui| {
            // As the source: only grayed out without an overlay.
            ui.add_enabled_ui(over.is_some(), |ui| {
                ui.spacing_mut().slider_width = ui.available_width();
                let mut v = over.as_ref().map_or(1.0, |o| choice.opacity_of(o));
                let r = ui.add(Slider::new(&mut v, 0.1..=1.0).step_by(0.05).show_value(false));
                if r.changed()
                    && let Some(o) = &over
                {
                    choice.opacity.insert(o.id.to_string(), v);
                }
                r.on_hover_text(over.as_ref().map_or(String::new(), |o| tr!("How see-through {overlay} is", overlay = o.label)))
                    .on_disabled_hover_text(tr!("Pick an overlay first"));
            });
        });
        if self.three_d.is_none() {
            let mut on = self.keys.globe.get();
            if layers::switch(ui, &mut on, tr!("Globe"), Swatch::None, tr!("Zoomed out, show the Earth as a globe")).changed() {
                self.keys.globe.set(&on);
                ui.ctx().request_repaint();
            }
        }
        if choice != was {
            self.overlay_key().set(&choice);
            ui.ctx().request_repaint();
        }
    }
}
