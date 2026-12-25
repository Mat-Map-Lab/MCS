//! A plugin's panel as it describes it (protocol 2's `view`): a list of a few kinds of widgets that
//! MCS draws itself. Everything is checked here, off the UI thread, before any of it is drawn:
//! sizes, numbers, ids. Numbers with a `quantity` are SI, both ways.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::Value;

use crate::manifest::{PluginChoice, PluginQuantity};

/// Widgets in a view, those within others included.
pub const MAX_ITEMS: usize = 500;
/// Sections and rows within each other.
pub const MAX_DEPTH: usize = 6;
/// Characters in one text.
pub const MAX_TEXT: usize = 4000;
/// Characters in a label, a title, an id or a cell.
pub const MAX_LABEL: usize = 200;
pub const MAX_CHOICES: usize = 200;
pub const MAX_COLUMNS: usize = 20;
pub const MAX_ROWS: usize = 1000;
pub const MAX_SERIES: usize = 8;
/// Points in one line of a chart.
pub const MAX_POINTS: usize = 2000;
/// In a chart, whose scale would be infinite.
const MAX_NUMBER: f64 = 1e15;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct View {
    /// The plugin's own count, given back with what the user does (`uiAction`).
    #[serde(default)]
    pub revision: u64,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Item {
    Text {
        text: String,
        #[serde(default)]
        style: TextStyle,
    },
    /// A name and its number, in the user's unit.
    Value {
        label: String,
        /// None: not known now.
        value: Option<f64>,
        #[serde(default)]
        quantity: Option<PluginQuantity>,
        /// Shown after a number without a quantity.
        #[serde(default)]
        unit: String,
        #[serde(default)]
        decimals: u8,
    },
    /// 0 to 1.
    Progress {
        #[serde(default)]
        label: String,
        value: f64,
    },
    Separator {},
    Section {
        title: String,
        items: Vec<Item>,
    },
    /// Side by side, on to the next line where there is no room.
    Row {
        items: Vec<Item>,
    },
    Button {
        id: String,
        label: String,
        #[serde(default)]
        primary: bool,
        #[serde(default = "yes")]
        enabled: bool,
    },
    Checkbox {
        id: String,
        label: String,
        value: bool,
        #[serde(default = "yes")]
        enabled: bool,
    },
    Choice {
        id: String,
        label: String,
        value: String,
        choices: Vec<PluginChoice>,
        #[serde(default = "yes")]
        enabled: bool,
    },
    Number {
        id: String,
        label: String,
        value: f64,
        #[serde(default)]
        quantity: Option<PluginQuantity>,
        #[serde(default)]
        unit: String,
        #[serde(default)]
        min: Option<f64>,
        #[serde(default)]
        max: Option<f64>,
        #[serde(default = "two")]
        decimals: u8,
        #[serde(default = "yes")]
        enabled: bool,
    },
    /// A line of text the user types.
    Input {
        id: String,
        label: String,
        value: String,
        #[serde(default)]
        hint: String,
        #[serde(default = "yes")]
        enabled: bool,
    },
    Table {
        columns: Vec<Column>,
        rows: Vec<Vec<Cell>>,
    },
    /// Lines over a common x axis.
    Chart {
        #[serde(default)]
        title: String,
        #[serde(default)]
        x: Axis,
        #[serde(default)]
        y: Axis,
        series: Vec<Series>,
    },
}

fn yes() -> bool {
    true
}
fn two() -> u8 {
    2
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextStyle {
    #[default]
    Normal,
    Heading,
    /// Large, for the one number or word that matters.
    Big,
    Muted,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Column {
    pub title: String,
    /// Of the numbers in it.
    #[serde(default)]
    pub quantity: Option<PluginQuantity>,
    #[serde(default)]
    pub decimals: u8,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Cell {
    Number(f64),
    Text(String),
    Empty(()),
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Axis {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub quantity: Option<PluginQuantity>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Series {
    pub name: String,
    /// `[x, y]`, in the order they are joined.
    pub points: Vec<[f64; 2]>,
}

/// What the user did in a panel, for the plugin.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub id: String,
    /// The new value of a control (SI); None: a button was clicked.
    pub value: Option<Value>,
}

/// A view a service sent.
pub fn read(v: Value) -> Result<View, String> {
    let view: View = serde_json::from_value(v).map_err(|e| e.to_string())?;
    view.check(true)?;
    Ok(view)
}

/// The view a run wrote as its result: nobody would hear a control, so it can't have any.
pub fn read_result(text: &str) -> Result<View, String> {
    let view: View = serde_json::from_str(text).map_err(|e| e.to_string())?;
    view.check(false)?;
    Ok(view)
}

impl View {
    fn check(&self, controls: bool) -> Result<(), String> {
        let mut c = Check {
            controls,
            items: 0,
            ids: HashSet::new(),
        };
        c.all(&self.items, 1)
    }
}

struct Check<'a> {
    controls: bool,
    items: usize,
    ids: HashSet<&'a str>,
}

fn short(what: &str, s: &str, most: usize) -> Result<(), String> {
    match s.chars().nth(most) {
        Some(_) => Err(format!("{what} is over {most} characters")),
        None => Ok(()),
    }
}

fn at_most(what: &str, n: usize, most: usize) -> Result<(), String> {
    if n > most { Err(format!("{n} {what}, at most {most}")) } else { Ok(()) }
}

fn places(n: u8) -> Result<(), String> {
    if n > 9 { Err(format!("{n} decimals, at most 9")) } else { Ok(()) }
}

impl<'a> Check<'a> {
    fn all(&mut self, items: &'a [Item], depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err(format!("sections and rows more than {MAX_DEPTH} deep"));
        }
        self.items += items.len();
        at_most("widgets", self.items, MAX_ITEMS)?;
        items.iter().try_for_each(|i| self.item(i, depth))
    }

    fn control(&mut self, id: &'a str, label: &str) -> Result<(), String> {
        if !self.controls {
            return Err(format!("\"{id}\": a run's result can't have controls"));
        }
        if id.is_empty() {
            return Err(format!("the control \"{label}\" has no id"));
        }
        short("an id", id, MAX_LABEL)?;
        short("a label", label, MAX_LABEL)?;
        if self.ids.insert(id) {
            Ok(())
        } else {
            Err(format!("the id \"{id}\" is used twice"))
        }
    }

    fn item(&mut self, item: &'a Item, depth: usize) -> Result<(), String> {
        match item {
            Item::Text { text, .. } => short("a text", text, MAX_TEXT),
            Item::Value { label, unit, decimals, .. } => {
                short("a label", label, MAX_LABEL)?;
                short("a unit", unit, MAX_LABEL)?;
                places(*decimals)
            }
            Item::Progress { label, .. } => short("a label", label, MAX_LABEL),
            Item::Separator {} => Ok(()),
            Item::Section { title, items } => {
                short("a title", title, MAX_LABEL)?;
                self.all(items, depth + 1)
            }
            Item::Row { items } => self.all(items, depth + 1),
            Item::Button { id, label, .. } | Item::Checkbox { id, label, .. } => self.control(id, label),
            Item::Choice { id, label, choices, .. } => {
                self.control(id, label)?;
                at_most("choices", choices.len(), MAX_CHOICES)?;
                choices.iter().try_for_each(|c| short("a choice", &c.label, MAX_LABEL))
            }
            Item::Number {
                id,
                label,
                unit,
                min,
                max,
                decimals,
                ..
            } => {
                self.control(id, label)?;
                short("a unit", unit, MAX_LABEL)?;
                places(*decimals)?;
                match (min, max) {
                    (Some(lo), Some(hi)) if lo > hi => Err(format!("\"{id}\": min is above max")),
                    _ => Ok(()),
                }
            }
            Item::Input { id, label, value, hint, .. } => {
                self.control(id, label)?;
                short("a value", value, MAX_TEXT)?;
                short("a hint", hint, MAX_LABEL)
            }
            Item::Table { columns, rows } => {
                at_most("columns", columns.len(), MAX_COLUMNS)?;
                at_most("rows", rows.len(), MAX_ROWS)?;
                for c in columns {
                    short("a title", &c.title, MAX_LABEL)?;
                    places(c.decimals)?;
                }
                for r in rows {
                    if r.len() != columns.len() {
                        return Err(format!("a table row has {} cells for {} columns", r.len(), columns.len()));
                    }
                    for c in r {
                        if let Cell::Text(s) = c {
                            short("a cell", s, MAX_LABEL)?;
                        }
                    }
                }
                Ok(())
            }
            Item::Chart { title, x, y, series } => {
                for s in [title, &x.label, &y.label] {
                    short("a title", s, MAX_LABEL)?;
                }
                at_most("lines in a chart", series.len(), MAX_SERIES)?;
                series.iter().try_for_each(|s| {
                    short("a name", &s.name, MAX_LABEL)?;
                    at_most("points in a line", s.points.len(), MAX_POINTS)?;
                    match s.points.iter().flatten().find(|v| v.abs() > MAX_NUMBER) {
                        Some(v) => Err(format!("{v} in a chart is too large")),
                        None => Ok(()),
                    }
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn of(items: Value) -> Result<View, String> {
        read(json!({ "revision": 3, "items": items }))
    }

    #[test]
    fn every_widget_reads() {
        let v = of(json!([
            { "type": "text", "text": "Hello", "style": "big" },
            { "type": "value", "label": "Distance", "value": 12.5, "quantity": "dist", "decimals": 1 },
            { "type": "value", "label": "Not known", "value": null },
            { "type": "progress", "value": 0.5 },
            { "type": "separator" },
            { "type": "section", "title": "Controls", "items": [
                { "type": "row", "items": [
                    { "type": "button", "id": "go", "label": "Go" },
                    { "type": "checkbox", "id": "on", "label": "On", "value": true }
                ] },
                { "type": "choice", "id": "c", "label": "Which", "value": "a", "choices": [{ "value": "a", "label": "A" }] },
                { "type": "number", "id": "n", "label": "Height", "value": 1, "quantity": "alt", "min": 0, "max": 9 },
                { "type": "input", "id": "i", "label": "Name", "value": "" }
            ] },
            { "type": "table", "columns": [{ "title": "Leg" }, { "title": "Length", "quantity": "dist" }], "rows": [["1", 200], ["2", null]] },
            { "type": "chart", "x": { "label": "Distance", "quantity": "dist" }, "series": [{ "name": "Ground", "points": [[0, 1], [5, 2.5]] }] }
        ]))
        .unwrap();
        assert_eq!((v.revision, v.items.len()), (3, 8));
        assert!(matches!(&v.items[6], Item::Table { rows, .. } if rows[1][1] == Cell::Empty(()) && rows[0][1] == Cell::Number(200.0)));
    }

    #[test]
    fn what_could_hold_the_window_up_is_refused() {
        let text = |n: usize| json!({ "type": "text", "text": "x".repeat(n) });
        let button = json!({ "type": "button", "id": "a", "label": "A" });
        assert!(of(json!([button, button])).unwrap_err().contains("used twice"));
        assert!(of(json!([text(MAX_TEXT)])).is_ok());
        assert!(of(json!([text(MAX_TEXT + 1)])).unwrap_err().contains("over 4000 characters"));
        assert!(of(json!(vec![text(1); MAX_ITEMS + 1])).unwrap_err().contains("at most 500"));
        let mut deep = text(1);
        for _ in 0..MAX_DEPTH {
            deep = json!({ "type": "row", "items": [deep] });
        }
        assert!(of(json!([deep])).unwrap_err().contains("deep"));
        let points = vec![[0, 0]; MAX_POINTS + 1];
        assert!(
            of(json!([{ "type": "chart", "series": [{ "name": "a", "points": points }] }]))
                .unwrap_err()
                .contains("at most 2000")
        );
        assert!(
            of(json!([{ "type": "table", "columns": [{ "title": "A" }], "rows": [[1, 2]] }]))
                .unwrap_err()
                .contains("2 cells for 1")
        );
        assert!(
            of(json!([{ "type": "value", "label": "a", "value": 1, "decimals": 200 }]))
                .unwrap_err()
                .contains("at most 9")
        );
        assert!(of(json!([{ "type": "iframe" }])).unwrap_err().contains("unknown variant"));
        assert!(
            of(json!([{ "type": "button", "id": "a", "label": "A", "colour": "red" }]))
                .unwrap_err()
                .contains("unknown field")
        );
    }

    #[test]
    fn a_result_has_no_controls() {
        assert!(read_result(r#"{ "items": [{ "type": "text", "text": "Clear" }] }"#).is_ok());
        let e = read_result(r#"{ "items": [{ "type": "section", "title": "A", "items": [{ "type": "button", "id": "go", "label": "Go" }] }] }"#);
        assert!(e.unwrap_err().contains("can't have controls"));
    }
}
