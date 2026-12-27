//! The user's own HUD elements (src/panels/hud/userItems.ts): a line of text with a live value in
//! it, one of the readouts, one of the extra sources (`mcs_vehicle::sources`: hundreds, so the hub
//! sends only the ones in use) or a value the vehicle sends by name. Their place is in the layout.

use mcs_ui::tr;
use std::collections::HashSet;

use egui::{Align, Color32, Context, Id};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::readouts::{READOUTS, ReadoutValue};
use mcs_vehicle::vehicle::VehicleState;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::plots::picker::{self, NAMED};
use mcs_pages::params::Params;
use mcs_platform::settings::Key;
use mcs_ui::theme;
use mcs_ui::units::{METRIC, Units, fixed};

pub const ITEMS: Key<Items> = Key::new("hud.userItems.v1", Items::default);
/// What their element ids start with.
pub const PREFIX: &str = "user:";
/// Where the value goes in the text; without it, it follows the text.
pub const MARK: &str = "{value}";
pub const MAX_TEXT: usize = 80;
pub const MAX_DECIMALS: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Center,
    Right,
}

impl Side {
    pub fn align(self) -> Align {
        match self {
            Self::Left => Align::Min,
            Self::Center => Align::Center,
            Self::Right => Align::Max,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserItem {
    /// Its element id.
    pub id: String,
    pub text: String,
    /// A readout's, source's or `named:` id; "": text only.
    pub source: String,
    pub show_unit: bool,
    /// None: as many as the source usually has.
    pub decimals: Option<usize>,
    pub align: Side,
    /// "#rrggbb"
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(from = "Vec<Value>")]
pub struct Items(pub Vec<UserItem>);

impl From<Vec<Value>> for Items {
    /// Anything malformed (an edited profile) is put right or left out.
    fn from(saved: Vec<Value>) -> Self {
        let mut seen = HashSet::new();
        let items = saved.iter().filter_map(|v| {
            let text = |key: &str| v.get(key).and_then(Value::as_str);
            let id = text("id").filter(|id| id.starts_with(PREFIX) && seen.insert(id.to_string()))?;
            let decimals = v.get("decimals").and_then(Value::as_u64).map(|n| n as usize);
            Some(UserItem {
                text: text("text").unwrap_or_default().chars().take(MAX_TEXT).collect(),
                source: current_id(text("source").unwrap_or_default()).into(),
                show_unit: v.get("showUnit").and_then(Value::as_bool).unwrap_or(true),
                decimals: decimals.filter(|n| *n <= MAX_DECIMALS),
                align: match text("align") {
                    Some("center") => Side::Center,
                    Some("right") => Side::Right,
                    _ => Side::Left,
                },
                color: text("color")
                    .filter(|c| c.len() == 7 && theme::from_hex(c).is_some())
                    .unwrap_or("#ffffff")
                    .into(),
                id: id.into(),
            })
        });
        Self(items.collect())
    }
}

/// The id a source saved by an older version has now (src/core/sourceRenames.ts).
fn current_id(id: &str) -> &str {
    if id == "ch3percent" { "rcin3Percent" } else { id }
}

fn is_readout(id: &str) -> bool {
    READOUTS.iter().any(|r| r.id == id)
}

/// Decimals of a value sent by name.
const NAMED_DECIMALS: usize = 2;

/// Its decimals usually, None for one not in this version; and its unit with the space before it.
fn shown_as(id: &str, u: &Units) -> Option<(usize, String)> {
    if id.starts_with(NAMED) {
        return Some((NAMED_DECIMALS, String::new()));
    }
    let s = picker::find(id)?;
    let unit = match s.unit(u) {
        unit @ ("" | "°" | "%") => unit.into(),
        unit => format!(" {unit}"),
    };
    Some((s.decimals(u), unit))
}

impl UserItem {
    pub fn blank() -> Self {
        use std::hash::{BuildHasher, RandomState};
        Self {
            id: format!("{PREFIX}{:08x}", RandomState::new().hash_one(0u8) as u32),
            text: String::new(),
            source: String::new(),
            show_unit: true,
            decimals: None,
            align: Side::Left,
            color: "#ffffff".into(),
        }
    }

    pub fn color32(&self) -> Color32 {
        theme::from_hex(&self.color).unwrap_or(Color32::WHITE)
    }

    /// The value with its unit, "--" when not known. `sample`: the editor's sample vehicle, where
    /// a source it has no value for shows a made-up one.
    fn value(&self, v: Option<&VehicleState>, units: &Units, sample: bool) -> String {
        let Some((usual, unit)) = shown_as(&self.source, units) else {
            return "--".into();
        };
        let known = v.and_then(|v| {
            if is_readout(&self.source) {
                v.readouts.get(&self.source)
            } else {
                v.sources.get(&self.source)
            }
        });
        let s = picker::find(&self.source);
        let made_up = || {
            if s.is_some_and(|s| s.text) {
                ReadoutValue::Text(tr!("Text").into())
            } else {
                ReadoutValue::Number(12.3)
            }
        };
        let n = match known.cloned().or_else(|| sample.then(made_up)) {
            None => return "--".into(),
            Some(ReadoutValue::Text(t)) => return t,
            Some(ReadoutValue::Number(n)) => n * s.map_or(1.0, |s| s.factor(units)),
        };
        if !n.is_finite() {
            return "--".into();
        }
        fixed(n, self.decimals.unwrap_or(usual)) + if self.show_unit { &unit } else { "" }
    }

    fn with(&self, value: &str) -> String {
        if self.source.is_empty() {
            self.text.clone()
        } else if self.text.contains(MARK) {
            self.text.replace(MARK, value)
        } else if self.text.is_empty() {
            value.into()
        } else {
            format!("{} {value}", self.text)
        }
    }

    /// The line it draws.
    pub fn line(&self, v: Option<&VehicleState>, units: &Units, sample: bool) -> String {
        self.with(&self.value(v, units, sample))
    }

    /// As long as its line usually is: the box must not change size with the live value.
    pub fn typical_chars(&self) -> usize {
        let value = if picker::find(&self.source).is_some_and(|s| s.text) {
            "x".repeat(10)
        } else {
            let (usual, unit) = shown_as(&self.source, &METRIC).unwrap_or((1, String::new()));
            fixed(888.0, self.decimals.unwrap_or(usual)) + if self.show_unit { &unit } else { "" }
        };
        self.with(&value).chars().count().max(6)
    }

    /// Its name in lists: its text, else its source.
    pub fn label(&self) -> String {
        let text = self.text.replace(MARK, "").split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            text
        } else if self.source.is_empty() {
            tr!("New item").into()
        } else {
            picker::label(&self.source).into()
        }
    }
}

/// Have the hub send the sources the items show, and read the parameters some are worked out
/// with. Every frame is fine.
pub fn watch(ctx: &Context, hub: &Hub, params: &Params) {
    let mut ids: Vec<String> = ITEMS.get().0.into_iter().map(|i| i.source).collect();
    ids.retain(|id| !id.is_empty() && !is_readout(id));
    ids.sort();
    ids.dedup();
    let id = Id::unique("hud sources");
    let before: Vec<String> = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    for s in ids.iter().filter_map(|id| picker::find(id)) {
        params.ask_for(s.params);
    }
    if ids != before {
        hub.watch_sources(ids.clone());
        ctx.data_mut(|d| d.insert_temp(id, ids));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_ui::units::Quantity;

    fn read(text: &str) -> Vec<UserItem> {
        serde_json::from_str::<Items>(text).unwrap().0
    }

    #[test]
    fn saved_items_are_put_right() {
        let items = read(
            r##"[{"id":"user:a","text":"Alt","source":"altRel","showUnit":false,"decimals":2,"align":"right","color":"#ff0000"},
                {"id":"user:a","text":"twice"},{"id":"gps"},7,{"id":"user:b","source":"ch3percent","decimals":99,"align":"up","color":"red"}]"##,
        );
        assert_eq!(items.len(), 2);
        assert_eq!((items[0].decimals, items[0].align, items[0].show_unit), (Some(2), Side::Right, false));
        let b = &items[1];
        assert_eq!(
            (b.source.as_str(), b.decimals, b.align, b.color.as_str()),
            ("rcin3Percent", None, Side::Left, "#ffffff")
        );
        assert!(picker::find(&b.source).is_some());
        let text = serde_json::to_string(&Items(items.clone())).unwrap();
        assert_eq!(read(&text), items);
    }

    #[test]
    fn the_value_is_in_the_text_or_after_it() {
        let mut v = VehicleState::new(1, 1);
        v.readouts.insert("altRel".into(), ReadoutValue::Number(100.0));
        v.readouts.insert("roll".into(), ReadoutValue::Number(5.0));
        let feet = METRIC.with(Quantity::Alt, "ft");
        let mut i = UserItem::blank();
        let line = |i: &UserItem| i.line(Some(&v), &feet, false);
        assert_eq!((line(&i).as_str(), i.label().as_str()), ("", "New item"));
        i.source = "altRel".into();
        assert_eq!((line(&i).as_str(), i.label().as_str()), ("328.1 ft", "Altitude"));
        i.text = "Alt".into();
        assert_eq!((line(&i).as_str(), i.line(None, &feet, false).as_str()), ("Alt 328.1 ft", "Alt --"));
        (i.text, i.show_unit, i.decimals) = ("H {value} now".into(), false, Some(0));
        assert_eq!((line(&i).as_str(), i.label().as_str()), ("H 328 now", "H now"));
        (i.text, i.source, i.show_unit, i.decimals) = (String::new(), "roll".into(), true, None);
        assert_eq!(line(&i), "5.0°");
        i.source = "named:rangeL".into();
        assert_eq!((line(&i).as_str(), i.line(Some(&v), &feet, true).as_str()), ("--", "12.30"));
    }
}
