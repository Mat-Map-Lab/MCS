//! A plugin's own settings as typed (the ParamEditor of src/system/PluginsSettings.tsx): kept as
//! they are typed until saved, numbers in SI.

use mcs_ui::tr;
use std::collections::BTreeMap;

use egui::{self, Ui, vec2};
use mcs_plugin::manifest::{PluginParam, PluginParamType, PluginParamValue, PluginQuantity};

use crate::widgets;
use mcs_ui::units::{self, Quantity};

/// A value as the user edits it.
#[derive(Debug, Clone, PartialEq)]
enum Field {
    Text(String),
    On(bool),
}

/// The settings of the plugin shown, as typed.
#[derive(Default)]
pub struct Editor {
    of: String,
    saved: BTreeMap<String, Field>,
    typed: BTreeMap<String, Field>,
}

pub(super) fn quantity(q: PluginQuantity) -> Quantity {
    match q {
        PluginQuantity::Alt => Quantity::Alt,
        PluginQuantity::Dist => Quantity::Dist,
        PluginQuantity::Short => Quantity::Short,
        PluginQuantity::Speed => Quantity::Speed,
        PluginQuantity::Vspeed => Quantity::Vspeed,
    }
}

fn shown(q: PluginQuantity, si: f64) -> f64 {
    units::saved().convert(quantity(q), si)
}

fn to_si(q: PluginQuantity, typed: f64) -> f64 {
    units::saved().to_si(quantity(q), typed)
}

fn symbol(q: PluginQuantity) -> &'static str {
    units::saved().label(quantity(q))
}

fn number_text(p: &PluginParam, si: f64) -> String {
    let n = p.quantity.map_or(si, |q| shown(q, si));
    mcs_logic::model::js_number_text((n * 1e4).round() / 1e4)
}

fn field(p: &PluginParam, v: Option<&PluginParamValue>) -> Field {
    match (p.kind, v) {
        (PluginParamType::Flag, v) => Field::On(v == Some(&PluginParamValue::Flag(true))),
        (_, Some(PluginParamValue::Number(n))) => Field::Text(number_text(p, *n)),
        (_, Some(PluginParamValue::Text(s))) => Field::Text(s.clone()),
        (_, Some(PluginParamValue::Flag(b))) => Field::Text(b.to_string()),
        (_, None) => Field::Text(String::new()),
    }
}

fn value(p: &PluginParam, f: &Field) -> Result<PluginParamValue, String> {
    let text = match f {
        Field::On(on) => return Ok(PluginParamValue::Flag(*on)),
        Field::Text(t) => t,
    };
    if p.kind != PluginParamType::Number {
        return Ok(PluginParamValue::Text(text.clone()));
    }
    let typed = text.trim().replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite());
    let typed = typed.ok_or_else(|| tr!("{setting}: type a number", setting = p.label))?;
    let si = p.quantity.map_or(typed, |q| to_si(q, typed));
    if p.min.is_some_and(|m| si < m) || p.max.is_some_and(|m| si > m) {
        let limit = |m: Option<f64>| m.map_or("…".into(), |m| number_text(p, m));
        let unit = p.quantity.map(|q| format!(" {}", symbol(q))).unwrap_or_default();
        return Err(tr!(
            "{setting}: {min} to {max}",
            setting = p.label,
            min = limit(p.min),
            max = limit(p.max) + &unit
        ));
    }
    Ok(PluginParamValue::Number(si))
}

pub type Values = BTreeMap<String, PluginParamValue>;

impl Editor {
    /// The values to save, or why they can't be, once a button is clicked. None goes back to the
    /// plugin's defaults by being empty.
    pub fn ui(&mut self, ui: &mut Ui, dir: &str, params: &[PluginParam], values: &Values) -> Option<Result<Values, String>> {
        let saved: BTreeMap<_, _> = params.iter().map(|p| (p.id.clone(), field(p, values.get(&p.id)))).collect();
        if self.of != dir || self.saved != saved {
            *self = Self {
                of: dir.into(),
                typed: saved.clone(),
                saved,
            };
        }
        for p in params {
            ui.push_id(&p.id, |ui| ui.horizontal(|ui| self.row(ui, p)));
        }
        ui.add_space(4.0);
        let dirty = self.typed != self.saved;
        ui.horizontal(|ui| {
            let save = ui.add_enabled(dirty, egui::Button::new(tr!("Save settings"))).clicked();
            if ui.add_enabled(dirty, egui::Button::new(tr!("Undo changes"))).clicked() {
                self.typed = self.saved.clone();
            }
            let defaults = ui
                .button(tr!("Defaults"))
                .on_hover_text(tr!("Every setting back to the plugin's default"))
                .clicked();
            if defaults {
                Some(Ok(Values::new()))
            } else {
                save.then(|| self.values(params))
            }
        })
        .inner
    }

    fn values(&self, params: &[PluginParam]) -> Result<Values, String> {
        let typed = params.iter().filter_map(|p| Some((p, self.typed.get(&p.id)?)));
        typed.map(|(p, f)| Ok((p.id.clone(), value(p, f)?))).collect()
    }

    fn row(&mut self, ui: &mut Ui, p: &PluginParam) {
        let height = ui.spacing().interact_size.y;
        let left = egui::Layout::left_to_right(egui::Align::Center);
        let cell = |ui: &mut Ui, width: f32, add: &mut dyn FnMut(&mut Ui)| {
            ui.allocate_ui_with_layout(vec2(width, height), left, |ui| {
                ui.set_min_width(width);
                add(ui);
            });
        };
        cell(ui, 220.0, &mut |ui| {
            ui.add(egui::Label::new(&p.label).truncate()).on_hover_text(&p.help);
        });
        let Some(f) = self.typed.get_mut(&p.id) else { return };
        cell(ui, 240.0, &mut |ui| match f {
            Field::On(on) => drop(ui.checkbox(on, "")),
            Field::Text(now) if p.kind == PluginParamType::Choice => {
                let options: Vec<_> = p.choices.iter().map(|c| (c.value.clone(), c.label.as_str())).collect();
                if let Some(picked) = widgets::choose(ui, "choice", 200.0, now, &options) {
                    *now = picked;
                }
            }
            Field::Text(text) => {
                ui.add(egui::TextEdit::singleline(text).desired_width(140.0));
                if let Some(q) = p.quantity {
                    widgets::small(ui, symbol(q));
                }
            }
        });
        if !p.help.is_empty() {
            super::small_wrapped(ui, &p.help);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn param(v: serde_json::Value) -> PluginParam {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn typed_values_are_checked_before_they_are_saved() {
        let p = param(serde_json::json!({ "id": "agl", "label": "Antenna height", "type": "number", "quantity": "alt", "default": 1.5, "min": 0, "max": 100 }));
        assert_eq!(field(&p, Some(&PluginParamValue::Number(1.500_004))), Field::Text("1.5".into()));
        let typed = |t: &str| value(&p, &Field::Text(t.into()));
        assert_eq!(typed(" 2,5 "), Ok(PluginParamValue::Number(2.5)));
        assert_eq!(typed(""), Err("Antenna height: type a number".into()));
        assert_eq!(typed("inf"), Err("Antenna height: type a number".into()));
        assert_eq!(typed("101"), Err("Antenna height: 0 to 100 m".into()));
        let flag = param(serde_json::json!({ "id": "f", "label": "F", "type": "flag", "default": false }));
        assert_eq!(value(&flag, &field(&flag, None)), Ok(PluginParamValue::Flag(false)));
    }
}
