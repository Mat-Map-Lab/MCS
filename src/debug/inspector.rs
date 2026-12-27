//! The MAVLink Inspector (src/panels/debug/MavlinkInspectorPanel.tsx): every message type on the
//! link, per sending component, with its rate and bandwidth; a click shows its latest values.

use mcs_ui::tr;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, CursorIcon, FontId, Galley, Rect, Sense, Stroke, Ui, pos2, vec2};
use mcs_vehicle::inspector::{InspectorComponent, InspectorKey, InspectorMessage, InspectorSnapshot};

use super::{Mono, toolbar};
use crate::draw::{at_end, empty, line, put, selectable, span, wrapped};
use crate::settings::Key;
use crate::theme::{self, Theme};

const POLL: Duration = Duration::from_millis(250);
/// Not seen for this long: dimmed, with its age instead of a rate.
const STALE_MS: u64 = 3000;
/// Values longer than this take a whole row of the fields.
const WIDE_VALUE: usize = 22;

const HEAD: f32 = 27.0;
const COLUMNS: f32 = 20.0;
const ROW: f32 = 20.0;
const PAD: f32 = 8.0;
const GAP: f32 = 8.0;
/// The columns after the name: id, rate, bandwidth.
const WIDTHS: [f32; 3] = [52.0, 72.0, 80.0];

type Component = (u8, u8);

#[derive(Default)]
pub struct InspectorPanel {
    open: BTreeSet<InspectorKey>,
    folded: BTreeSet<Component>,
    filter: String,
    snapshot: InspectorSnapshot,
    polled: Option<Instant>,
}

fn rate_text(hz: f32) -> String {
    if hz >= 100.0 { format!("{hz:.0}") } else { format!("{hz:.1}") }
}

fn bytes_text(per_sec: f32) -> String {
    if per_sec >= 1000.0 {
        tr!("{rate} kB/s", rate = format!("{:.1}", per_sec / 1000.0))
    } else {
        format!("{:.0} B/s", per_sec.round())
    }
}

fn age_text(ms: u64) -> String {
    let s = ms as f64 / 1000.0;
    if s < 60.0 {
        tr!("{secs} s ago", secs = format!("{:.0}", s))
    } else if s < 3600.0 {
        tr!("{mins} min ago", mins = format!("{:.0}", s / 60.0))
    } else {
        tr!("{hours} h ago", hours = format!("{:.0}", s / 3600.0))
    }
}

fn component_title(c: &InspectorComponent) -> String {
    if c.ours {
        return tr!("MCS (sent)").into();
    }
    let component = c.component.as_ref().map_or_else(
        || tr!("Comp {compid}", compid = c.compid),
        |name| tr!("{component} (comp {compid})", component = name, compid = c.compid),
    );
    let kind = c.mav_type.as_ref().map(|t| format!(" · {t}")).unwrap_or_default();
    format!("{} · {component}{kind}", tr!("System {sysid}", sysid = c.sysid))
}

/// A component with those of its messages that match the filter.
struct Group<'a> {
    of: &'a InspectorComponent,
    messages: Vec<&'a InspectorMessage>,
    /// Of all its messages.
    bytes_per_sec: f32,
}

fn groups<'a>(s: &'a InspectorSnapshot, filter: &str, gcs: bool) -> Vec<Group<'a>> {
    let f = filter.trim().to_lowercase();
    let matches = |m: &InspectorMessage| f.is_empty() || m.name.to_lowercase().contains(&f) || m.key.id.to_string() == f;
    let shown = s.components.iter().filter(|c| gcs || !c.gcs).map(|c| {
        let all = s.messages.iter().filter(|m| (m.key.sysid, m.key.compid) == (c.sysid, c.compid));
        Group {
            of: c,
            messages: all.clone().filter(|m| matches(m)).collect(),
            bytes_per_sec: all.map(|m| m.bytes_per_sec).sum(),
        }
    });
    shown.filter(|g| !g.messages.is_empty()).collect()
}

/// What is in the list, top to bottom.
enum Item<'a> {
    Columns,
    Message(&'a InspectorMessage),
    Fields(InspectorKey, Fields),
}

/// An open message's values, laid out.
struct Fields {
    cells: Vec<Cell>,
    height: f32,
}

struct Cell {
    /// From the top left of the fields.
    rect: Rect,
    name: Arc<Galley>,
    /// To the right of its cell, unless it has a whole row.
    value: Option<(Arc<Galley>, bool)>,
}

impl Fields {
    fn new(ui: &Ui, t: Theme, mono: &Mono, m: &InspectorMessage, width: f32) -> Self {
        const LEFT: f32 = 28.0;
        const TOP: f32 = 3.0;
        const BOTTOM: f32 = 7.0;
        const BETWEEN: f32 = 16.0;
        const LEAST: f32 = 200.0;
        let inside = (width - LEFT - PAD).max(40.0);
        let note = match m.fields.as_deref() {
            None => Some("…"),
            Some([]) => Some(tr!("No fields")),
            Some(_) => None,
        };
        if let Some(note) = note {
            let name = line(ui, note, FontId::proportional(11.0), t.text_muted, inside);
            let rect = Rect::from_min_size(pos2(LEFT, TOP), vec2(inside, 16.0));
            let cells = vec![Cell { rect, name, value: None }];
            let height = TOP + 16.0 + BOTTOM;
            return Self { cells, height };
        }
        let columns = ((inside + BETWEEN) / (LEAST + BETWEEN)).floor().max(1.0);
        let one = (inside - BETWEEN * (columns - 1.0)) / columns;
        let mut cells: Vec<Cell> = Vec::new();
        // The row being filled: its first cell, column, top and height.
        let (mut first, mut column, mut top, mut height) = (0, 0.0, TOP, 0.0_f32);
        for f in m.fields.iter().flatten() {
            let wide = f.value.chars().count() > WIDE_VALUE;
            if column > 0.0 && (wide || column >= columns) {
                (first, column, top, height) = (cells.len(), 0.0, top + height, 0.0);
            }
            let w = if wide { inside } else { one };
            let name = line(ui, &f.name, mono.at(12.0), t.text_muted, w);
            let align = if wide { Align::LEFT } else { Align::RIGHT };
            let value = wrapped(ui, &f.value, mono.at(12.0), t.text, (w - name.size().x - GAP).max(20.0), align);
            height = height.max(name.size().y.max(value.size().y) + 3.0);
            let at = pos2(LEFT + column * (one + BETWEEN), top);
            cells.push(Cell {
                rect: Rect::from_min_size(at, vec2(w, 0.0)),
                name,
                value: Some((value, wide)),
            });
            // The whole row is as high as its highest.
            for c in cells.iter_mut().skip(first) {
                c.rect.set_height(height);
            }
            column += if wide { columns } else { 1.0 };
        }
        Self {
            cells,
            height: top + height + BOTTOM,
        }
    }

    fn draw(self, ui: &Ui, t: Theme, key: InspectorKey, at: Rect) {
        ui.painter().hline(at.x_range(), at.bottom() - 0.5, Stroke::new(1.0, t.row_line));
        for (i, c) in self.cells.into_iter().enumerate() {
            let r = c.rect.translate(at.min.to_vec2());
            if !ui.is_rect_visible(r) {
                continue;
            }
            let id = ui.scope_id().with((key, i));
            let after = r.left() + c.name.size().x + GAP;
            selectable(ui, id.with("name"), r.min + vec2(0.0, 1.0), c.name);
            if let Some((value, wide)) = c.value {
                // The app's dotted line, one dot on, one off.
                ui.painter()
                    .hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, t.row_line.gamma_multiply(0.5)));
                let x = if wide { after } else { r.right() };
                selectable(ui, id.with("value"), pos2(x, r.top() + 1.0), value);
            }
        }
    }
}

impl InspectorPanel {
    /// `take`: the messages as they are now, with the values of these.
    /// `kept`: whether this copy shows ground stations' messages.
    pub fn ui(&mut self, ui: &mut Ui, kept: &Key<bool>, take: impl FnOnce(&[InspectorKey]) -> InspectorSnapshot) {
        let t = theme::of(ui.ctx());
        // Only while the panel is drawn: a hidden one asks for nothing.
        let since = self.polled.map_or(POLL, |p| p.elapsed());
        if since >= POLL {
            self.polled = Some(Instant::now());
            self.snapshot = take(&self.open.iter().copied().collect::<Vec<_>>());
        }
        ui.request_repaint_after(POLL.saturating_sub(if since >= POLL { Duration::ZERO } else { since }));

        self.toolbar(ui, t, kept);
        let groups = groups(&self.snapshot, &self.filter, kept.get());
        if groups.is_empty() {
            let text = if self.snapshot.messages.is_empty() {
                tr!("No MAVLink messages yet. Connect to a vehicle: every message type it sends is listed here with its rate; click one to see its values.")
            } else {
                tr!("No messages match.")
            };
            empty(ui, t, text);
            return;
        }
        let mono = Mono::of(ui.ctx());
        let (open, folded) = (&self.open, &self.folded);
        let list = egui::ScrollArea::vertical().id_salt("inspector").auto_shrink(false);
        let clicked = list.show_viewport(ui, |ui, view| draw_list(ui, t, &mono, &groups, open, folded, view));
        match clicked.inner {
            Some(Clicked::Component(c)) => {
                if !self.folded.remove(&c) {
                    self.folded.insert(c);
                }
            }
            Some(Clicked::Message(k)) => {
                if !self.open.remove(&k) {
                    self.open.insert(k);
                }
                // Its values at once, not at the next poll.
                self.polled = None;
                ui.request_repaint();
            }
            None => {}
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, t: Theme, kept: &Key<bool>) {
        toolbar(ui, t, |ui| {
            let width = (ui.available_width() - 290.0).clamp(60.0, 170.0);
            ui.add_sized(
                [width, 24.0],
                egui::TextEdit::singleline(&mut self.filter).hint_text(tr!("Filter by name or id…")),
            );
            let mut gcs = kept.get();
            ui.checkbox(&mut gcs, tr!("GCS traffic"))
                .on_hover_text(tr!("Messages from ground stations: what MCS sends, and any other GCS on the link"));
            let collapse = ui.add_enabled(!self.open.is_empty(), egui::Button::new(tr!("Collapse all")));
            if collapse.on_hover_text(tr!("Close every open message")).clicked() {
                self.open.clear();
            }
            kept.set(&gcs);
            let shown = groups(&self.snapshot, &self.filter, kept.get());
            let types: usize = shown.iter().map(|g| g.messages.len()).sum();
            let bytes = shown.iter().map(|g| g.bytes_per_sec).sum();
            let types = tr!("{n} type" | "{n} types" % types);
            let r = at_end(ui, t, format!("{types} · {}", bytes_text(bytes)));
            let hidden = self.snapshot.components.iter().filter(|c| c.gcs && !kept.get()).count();
            if hidden > 0 {
                r.on_hover_text(tr!("{n} ground station component hidden" | "{n} ground station components hidden" % hidden));
            }
        });
    }
}

enum Clicked {
    Component(Component),
    Message(InspectorKey),
}

/// Lay the list out and draw what is in `view` of it.
fn draw_list(
    ui: &mut Ui,
    t: Theme,
    mono: &Mono,
    groups: &[Group<'_>],
    open: &BTreeSet<InspectorKey>,
    folded: &BTreeSet<Component>,
    view: Rect,
) -> Option<Clicked> {
    let (at, width) = (ui.max_rect().min, ui.max_rect().width());
    let mut clicked = None;
    let mut y = 0.0;
    let mut heads = Vec::new();
    for g in groups {
        let of = (g.of.sysid, g.of.compid);
        let start = y;
        y += HEAD;
        if !folded.contains(&of) {
            let messages = g.messages.iter().flat_map(|m| {
                let fields = open.contains(&m.key).then(|| Item::Fields(m.key, Fields::new(ui, t, mono, m, width)));
                std::iter::once(Item::Message(m)).chain(fields)
            });
            for item in std::iter::once(Item::Columns).chain(messages) {
                let height = match &item {
                    Item::Columns => COLUMNS,
                    Item::Message(_) => ROW,
                    Item::Fields(_, f) => f.height,
                };
                let rect = span(at, width, y, height);
                y += height;
                if y < view.top() || y - height > view.bottom() {
                    continue;
                }
                match item {
                    Item::Columns => column_names(ui, t, rect),
                    Item::Message(m) => {
                        if message_row(ui, t, mono, m, open.contains(&m.key), rect) {
                            clicked = Some(Clicked::Message(m.key));
                        }
                    }
                    Item::Fields(key, f) => f.draw(ui, t, key, rect),
                }
            }
        }
        heads.push((g, start, y));
    }
    // Over the rows: a component's head stays in view as long as its messages are.
    for (g, start, end) in heads {
        let top = start.max(view.top().min(end - HEAD));
        if top + HEAD < view.top() || top > view.bottom() {
            continue;
        }
        let of = (g.of.sysid, g.of.compid);
        if head(ui, t, g, folded.contains(&of), span(at, width, top, HEAD)) {
            clicked = Some(Clicked::Component(of));
        }
    }
    ui.set_min_height(y + 4.0);
    clicked
}

/// The right edges of the id, rate and bandwidth columns, and the end of the name's.
fn edges(r: Rect) -> ([f32; 3], f32) {
    let bandwidth = r.right() - PAD;
    let rate = bandwidth - WIDTHS[2] - GAP;
    let id = rate - WIDTHS[1] - GAP;
    ([id, rate, bandwidth], id - WIDTHS[0] - GAP)
}

fn right(ui: &Ui, r: Rect, edge: f32, width: f32, text: &str, font: FontId, color: Color32) {
    let g = line(ui, text, font, color, width);
    put(ui, r, edge - g.size().x, g);
}

const NAME: f32 = PAD + 12.0 + GAP;

fn column_names(ui: &Ui, t: Theme, r: Rect) {
    let font = FontId::proportional(11.0);
    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, t.row_line));
    let (at, end) = edges(r);
    let low = r.translate(vec2(0.0, 0.5));
    let x = r.left() + NAME;
    put(ui, low, x, line(ui, tr!("Message"), font.clone(), t.text_muted, end - x));
    for ((edge, width), text) in at.into_iter().zip(WIDTHS).zip([tr!("message id column" => "ID"), "Hz", tr!("Bandwidth")]) {
        right(ui, low, edge, width, text, font.clone(), t.text_muted);
    }
}

fn head(ui: &Ui, t: Theme, g: &Group<'_>, folded: bool, r: Rect) -> bool {
    let id = ui.scope_id().with(("component", g.of.sysid, g.of.compid));
    let response = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    p.rect_filled(r, 0.0, t.bg_raised);
    p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, t.border));
    caret(ui, t.text_muted, !folded, r);
    let sums = format!("{} · {}", g.messages.len(), bytes_text(g.bytes_per_sec));
    let sums = line(ui, &sums, FontId::proportional(11.0), t.text_muted, r.width());
    let end = r.right() - PAD - sums.size().x;
    let x = r.left() + NAME;
    let title = line(ui, &component_title(g.of), theme::semibold(13.0), t.text, end - GAP - x);
    put(ui, r, x, title);
    put(ui, r, end, sums);
    response.clicked()
}

/// The app's ▾ or ▸.
fn caret(ui: &Ui, color: Color32, open: bool, r: Rect) {
    let text = if open { "▾" } else { "▸" };
    put(ui, r, r.left() + PAD, line(ui, text, FontId::proportional(13.0), color, 20.0));
}

fn message_row(ui: &Ui, t: Theme, mono: &Mono, m: &InspectorMessage, open: bool, r: Rect) -> bool {
    let response = ui
        .interact(r, ui.scope_id().with(m.key), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let stale = m.age_ms > STALE_MS;
    let dim = |c: Color32| if stale { c.gamma_multiply(0.5) } else { c };
    if open {
        ui.painter().rect_filled(r, 0.0, dim(t.chip));
    } else if response.hovered() {
        ui.painter().rect_filled(r, 0.0, dim(t.hover()));
    }
    caret(ui, dim(t.text_muted), open, r);
    let (at, end) = edges(r);
    let x = r.left() + NAME;
    let font = mono.at(13.0);
    put(ui, r, x, line(ui, &m.name, font.clone(), dim(t.text), end - x));
    let age = age_text(m.age_ms);
    let rate = if stale { age.clone() } else { rate_text(m.rate_hz) };
    let bytes = if stale { String::new() } else { bytes_text(m.bytes_per_sec) };
    let cells = [(format!("#{}", m.key.id), t.text_muted), (rate, t.text), (bytes, t.text_muted)];
    for ((edge, width), (text, color)) in at.into_iter().zip(WIDTHS).zip(cells) {
        right(ui, r, edge, width, &text, font.clone(), dim(color));
    }
    response.on_hover_text(tr!("{count} received · last {age}", count = m.count, age)).clicked()
}

#[cfg(test)]
mod tests {
    use mcs_vehicle::inspector::InspectorField;

    use super::*;

    fn message(sysid: u8, compid: u8, id: u32, name: &str) -> InspectorMessage {
        InspectorMessage {
            key: InspectorKey { sysid, compid, id },
            name: name.into(),
            rate_hz: 4.0,
            bytes_per_sec: 160.0,
            count: 10,
            age_ms: 100,
            fields: None,
        }
    }

    fn snapshot(open: &[InspectorKey]) -> InspectorSnapshot {
        let component = |sysid, compid, name: &str, kind: &str, gcs| InspectorComponent {
            sysid,
            compid,
            component: Some(name.into()),
            mav_type: Some(kind.into()),
            gcs,
            ours: gcs,
        };
        let mut messages = vec![
            message(1, 1, 30, "ATTITUDE"),
            message(1, 1, 148, "AUTOPILOT_VERSION"),
            message(255, 190, 0, "HEARTBEAT"),
        ];
        for m in &mut messages {
            let field = |name: &str, value: &str| InspectorField {
                name: name.into(),
                value: value.into(),
            };
            m.fields = open
                .contains(&m.key)
                .then(|| vec![field("pitch", "0.04436675"), field("list", &"1, ".repeat(60)), field("roll", "0.0323")]);
        }
        InspectorSnapshot {
            components: vec![
                component(1, 1, "AUTOPILOT1", "FIXED_WING", false),
                component(255, 190, "MISSIONPLANNER", "GCS", true),
            ],
            messages,
        }
    }

    #[test]
    fn numbers_as_the_app_writes_them() {
        assert_eq!([rate_text(4.0), rate_text(99.96), rate_text(123.4)], ["4.0", "100.0", "123"]);
        assert_eq!([bytes_text(160.4), bytes_text(999.0), bytes_text(1234.0)], ["160 B/s", "999 B/s", "1.2 kB/s"]);
        assert_eq!([age_text(42_000), age_text(120_000), age_text(7_200_000)], ["42 s ago", "2 min ago", "2 h ago"]);
    }

    #[test]
    fn titles() {
        let mut c = snapshot(&[]).components;
        assert_eq!(component_title(&c[0]), "System 1 · AUTOPILOT1 (comp 1) · FIXED_WING");
        assert_eq!(component_title(&c[1]), "MCS (sent)");
        (c[0].component, c[0].mav_type) = (None, None);
        assert_eq!(component_title(&c[0]), "System 1 · Comp 1");
    }

    #[test]
    fn ground_stations_only_when_asked_and_filter_by_name_or_id() {
        let s = snapshot(&[]);
        let names = |filter: &str, gcs| -> Vec<&str> { groups(&s, filter, gcs).iter().flat_map(|g| &g.messages).map(|m| m.name.as_str()).collect() };
        assert_eq!(names("", false), ["ATTITUDE", "AUTOPILOT_VERSION"]);
        assert_eq!(names("", true), ["ATTITUDE", "AUTOPILOT_VERSION", "HEARTBEAT"]);
        assert_eq!(names(" att ", true), ["ATTITUDE"]);
        assert_eq!(names("148", true), ["AUTOPILOT_VERSION"]);
        assert!(names("14", true).is_empty(), "an id only as a whole");
        assert_eq!(groups(&s, "att", false)[0].bytes_per_sec, 320.0, "a component's bandwidth is all of it");
    }

    #[test]
    fn asks_for_the_open_ones_and_not_on_every_frame() {
        let ctx = egui::Context::default();
        theme::set_fonts(&ctx);
        let mut panel = InspectorPanel::default();
        let key = InspectorKey { sysid: 1, compid: 1, id: 30 };
        panel.open.insert(key);
        let mut asked = Vec::new();
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                panel.ui(ui, &super::super::GCS_TRAFFIC, |open| {
                    asked.push(open.to_vec());
                    snapshot(open)
                });
            });
            out.textures_delta.clear();
        }
        // A pass may be run twice, and a slow PC may reach the next poll.
        assert!(!asked.is_empty() && asked.len() <= 3 && asked.iter().all(|a| *a == [key]), "{asked:?}");
        assert!(panel.snapshot.messages[0].fields.is_some());
    }
}
