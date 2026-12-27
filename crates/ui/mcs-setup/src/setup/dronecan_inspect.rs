//! VEHICLE > DroneCAN > Inspector: every message on the bus, decoded, a field graphed over the
//! last minute, and its latest values as text.

use mcs_ui::tr;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use egui::{self, Align, Color32, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use mcs_dronecan::session::{CanInspect, CanMessageEntry, CanNode, CanTransferKind, InspectField, Session};

use super::dronecan_look::{self as look, SMALL};
use super::dronecan_text::{node_label, significant};
use mcs_ui::theme;

const GRAPH_SECONDS: f64 = 60.0;
const LIST: f32 = 340.0;

type Key = (u8, String, CanTransferKind);

#[derive(Default)]
pub struct Inspector {
    entries: Vec<CanMessageEntry>,
    pick: Option<Key>,
    data: Option<CanInspect>,
    /// The path of names of the field graphed.
    graph: Option<Vec<String>>,
    samples: VecDeque<(Instant, f64)>,
    listed: Option<Instant>,
    looked: Option<Instant>,
}

/// Whether `every` has passed since the last time this said so.
pub fn due(last: &mut Option<Instant>, every: Duration) -> bool {
    let is = last.is_none_or(|l| l.elapsed() >= every);
    if is {
        *last = Some(Instant::now());
    }
    is
}

fn kind(k: CanTransferKind) -> &'static str {
    match k {
        CanTransferKind::Message => "",
        CanTransferKind::Request => tr!("DroneCAN service message" => "request"),
        CanTransferKind::Response => tr!("DroneCAN service message" => "response"),
    }
}

fn field<'a>(fields: &'a [InspectField], path: &[String]) -> Option<&'a InspectField> {
    let (name, rest) = path.split_first()?;
    let f = fields.iter().find(|f| f.name == *name)?;
    if rest.is_empty() { Some(f) } else { field(&f.children, rest) }
}

impl Inspector {
    /// Look at the bus: while this tab shows.
    pub fn poll(&mut self, session: Option<&Session>) {
        let Some(s) = session else {
            return;
        };
        if due(&mut self.listed, Duration::from_secs(1)) {
            self.entries = s.inspector();
        }
        let Some((node, name, kind)) = &self.pick else {
            return;
        };
        if !due(&mut self.looked, Duration::from_millis(250)) {
            return;
        }
        self.data = s.inspect(*node, name, *kind);
        let graphed = self.graph.as_ref().zip(self.data.as_ref());
        if let Some(n) = graphed.and_then(|(path, d)| field(&d.fields, path)?.number) {
            self.samples.push_back((Instant::now(), n));
            while self.samples.front().is_some_and(|(at, _)| at.elapsed().as_secs_f64() > GRAPH_SECONDS) {
                self.samples.pop_front();
            }
        }
    }

    pub fn pick(&mut self, key: Key) {
        if self.pick.as_ref() != Some(&key) {
            self.pick = Some(key);
            (self.data, self.graph, self.looked) = (None, None, None);
            self.samples.clear();
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, connected: bool, nodes: &[CanNode]) {
        let t = theme::of(ui.ctx());
        let all = ui.available_rect_before_wrap();
        ui.allocate_rect(all, Sense::hover());
        let split = all.left() + LIST.min(all.width() * 0.5);
        let (left, right) = (all.with_max_x(split), all.with_min_x(split + 1.0));
        ui.painter().rect_filled(left, 0.0, t.bg_panel);
        ui.painter().vline(split, all.y_range(), Stroke::new(1.0, t.border));
        ui.scope_builder(UiBuilder::new().max_rect(left).id_salt("list"), |ui| {
            ui.set_clip_rect(left.intersect(ui.clip_rect()));
            self.list(ui, connected, nodes);
        });
        ui.scope_builder(UiBuilder::new().max_rect(right).id_salt("detail"), |ui| {
            ui.set_clip_rect(right.intersect(ui.clip_rect()));
            self.detail(ui, nodes);
        });
    }

    fn list(&mut self, ui: &mut Ui, connected: bool, nodes: &[CanNode]) {
        let t = theme::of(ui.ctx());
        if self.entries.is_empty() {
            return look::nothing(
                ui,
                if connected {
                    tr!("Nothing heard yet.")
                } else {
                    tr!("Connect to see the bus.")
                },
            );
        }
        let mut pick = None;
        egui::ScrollArea::vertical().id_salt("types").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(4.0);
            let mut node = None;
            // They come sorted by node.
            for e in &self.entries {
                if node != Some(e.node) {
                    node = Some(e.node);
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 21.0), Sense::hover());
                    let at = pos2(r.left() + 6.0, r.center().y);
                    ui.painter()
                        .text(at, egui::Align2::LEFT_CENTER, node_label(nodes, e.node), theme::bold(SMALL), t.text);
                }
                let key = (e.node, e.type_name.clone(), e.kind);
                let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 21.0), Sense::click());
                if self.pick.as_ref() == Some(&key) {
                    ui.painter().rect_filled(r, 0.0, t.accent.gamma_multiply(0.16));
                } else if response.hovered() {
                    ui.painter().rect_filled(r, 0.0, t.bg_raised);
                }
                let count = match e.hz {
                    hz if hz >= 10.0 => format!("{hz:.0} Hz"),
                    hz if hz >= 0.05 => format!("{hz:.1} Hz"),
                    _ => e.count.to_string(),
                };
                let right = pos2(r.right() - 8.0, r.center().y);
                let n = ui
                    .painter()
                    .text(right, egui::Align2::RIGHT_CENTER, count, egui::FontId::proportional(11.0), t.text_muted);
                let names = ui.painter().with_clip_rect(r.with_max_x(n.left() - 4.0).intersect(ui.clip_rect()));
                let font = egui::FontId::proportional(SMALL);
                let left = pos2(r.left() + 18.0, r.center().y);
                let name = names.text(left, egui::Align2::LEFT_CENTER, &e.type_name, font.clone(), t.text);
                names.text(pos2(name.right() + 6.0, left.y), egui::Align2::LEFT_CENTER, kind(e.kind), font, t.text_muted);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &e.type_name));
                let response = response.on_hover_text(match e.peer {
                    Some(peer) => tr!("id {id}, with node {peer}", id = e.type_id, peer),
                    None => tr!("id {id}", id = e.type_id),
                });
                if response.clicked() {
                    pick = Some(key);
                }
            }
        });
        if let Some(key) = pick {
            self.pick(key);
        }
    }

    fn detail(&mut self, ui: &mut Ui, nodes: &[CanNode]) {
        let t = theme::of(ui.ctx());
        let Some(key) = self.pick.clone() else {
            return look::nothing(ui, tr!("Pick a message on the left to see its fields."));
        };
        let count = self
            .entries
            .iter()
            .find(|e| (e.node, &e.type_name, e.kind) == (key.0, &key.1, key.2))
            .map_or(0, |e| e.count);
        look::status(ui, Color32::TRANSPARENT, |ui| {
            ui.label(look::strong(&key.1));
            ui.weak(tr!("from {node} · {count} heard", node = node_label(nodes, key.0), count));
            if self.graph.is_some() {
                look::push_right(ui, look::text_width(ui, tr!("Close graph")) + 16.0);
                if ui.button(tr!("Close graph")).on_hover_text(tr!("Stop graphing")).clicked() {
                    self.graph = None;
                }
            }
        });
        let all = ui.available_rect_before_wrap();
        let recent = all.with_min_y(all.bottom() - all.height() * 0.28);
        let graph = Rect::from_min_max(
            pos2(all.left(), recent.top() - if self.graph.is_some() { 170.0 } else { 0.0 }),
            recent.right_top(),
        );
        let part = |ui: &mut Ui, id: &str, r: Rect, add: &mut dyn FnMut(&mut Ui)| {
            ui.scope_builder(UiBuilder::new().max_rect(r).id_salt(id), |ui| {
                ui.set_clip_rect(r.intersect(ui.clip_rect()));
                add(ui);
            });
        };
        part(ui, "fields", all.with_max_y(graph.top()), &mut |ui| self.fields(ui));
        for r in [graph, recent] {
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, t.border));
        }
        if let Some(path) = &self.graph {
            part(ui, "graph", graph.shrink2(vec2(8.0, 4.0)), &mut |ui| plot(ui, &path.join("."), &self.samples));
        }
        part(ui, "recent", recent.shrink2(vec2(8.0, 4.0)), &mut |ui| {
            let lines = self.data.as_ref().map(|d| &d.recent[..]).unwrap_or_default();
            ui.label(RichText::new(tr!("Recent ({count})", count = lines.len())).size(SMALL).weak());
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                let newest: Vec<&str> = lines.iter().rev().map(String::as_str).collect();
                ui.add(egui::Label::new(RichText::new(newest.join("\n")).monospace().size(11.0)).extend());
            });
        });
    }

    fn fields(&mut self, ui: &mut Ui) {
        let Some(d) = &self.data else {
            egui::Frame::new().inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| ui.weak(tr!("Waiting…")));
            return;
        };
        let mut graph = None;
        egui::ScrollArea::vertical().id_salt("fields").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(4.0);
            for f in &d.fields {
                row(ui, f, &mut Vec::new(), self.graph.as_deref(), &mut graph);
            }
        });
        if graph.is_some() {
            self.graph = graph;
            self.samples.clear();
        }
    }
}

/// A field and what is in it; `chosen`: the one whose graph button was clicked.
fn row(ui: &mut Ui, f: &InspectField, path: &mut Vec<String>, graphed: Option<&[String]>, chosen: &mut Option<Vec<String>>) {
    let t = theme::of(ui.ctx());
    let depth = path.len() as f32;
    path.push(f.name.clone());
    let r = ui.allocate_ui_with_layout(vec2(ui.available_width(), 22.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(vec2(ui.available_width(), 22.0));
        ui.add_space(8.0 + 14.0 * depth);
        let name = ui.add(egui::Label::new(RichText::new(&f.name).monospace().size(SMALL)).selectable(false).extend());
        ui.add_space((180.0 - name.rect.width()).max(0.0) + 4.0);
        if f.number.is_some() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                let on = graphed == Some(&path[..]);
                let (r, b) = ui.allocate_exact_size(vec2(22.0, 18.0), Sense::click());
                let color = if on || b.hovered() { look_line(t.light) } else { t.text_muted };
                let at = |x: f32, y: f32| pos2(r.left() + 4.0 + 14.0 * x, r.bottom() - 4.0 - 10.0 * y);
                let line = vec![at(0.0, 0.1), at(0.35, 0.6), at(0.6, 0.35), at(1.0, 1.0)];
                ui.painter().add(egui::Shape::line(line, Stroke::new(1.5, color)));
                ui.painter().add(egui::Shape::line(
                    vec![at(0.0, 1.0), at(0.0, -0.1), at(1.0, -0.1)],
                    Stroke::new(1.0, t.text_muted),
                ));
                b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr!("Graph this field")));
                if b.on_hover_text(tr!("Graph this field")).clicked() {
                    *chosen = Some(path.clone());
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| value(ui, f));
            });
        } else {
            value(ui, f);
        }
    });
    let line = r.response.rect;
    ui.painter().hline(line.x_range(), line.bottom(), Stroke::new(1.0, t.row_line));
    for c in &f.children {
        row(ui, c, path, graphed, chosen);
    }
    path.pop();
}

fn value(ui: &mut Ui, f: &InspectField) {
    let text = RichText::new(f.value.as_deref().unwrap_or_default()).size(SMALL);
    ui.add(egui::Label::new(text).wrap());
}

/// The first line color of the app's plots (src/panels/tuning/LivePlot.tsx).
fn look_line(light: bool) -> Color32 {
    if light {
        Color32::from_rgb(0x25, 0x7d, 0xe0)
    } else {
        Color32::from_rgb(0x33, 0x8c, 0xed)
    }
}

fn plot(ui: &mut Ui, label: &str, samples: &VecDeque<(Instant, f64)>) {
    let t = theme::of(ui.ctx());
    let last = samples.back().copied();
    let now = last.map(|(_, v)| format!(" = {}", significant(v, 7))).unwrap_or_default();
    ui.label(
        RichText::new(format!("{label}{now} · {}", tr!("last {seconds} s", seconds = GRAPH_SECONDS)))
            .size(SMALL)
            .weak(),
    );
    let (r, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let Some((end, _)) = last else {
        return;
    };
    let (mut lo, mut hi) = samples.iter().fold((f64::MAX, f64::MIN), |(lo, hi), (_, v)| (lo.min(*v), hi.max(*v)));
    if hi <= lo {
        (lo, hi) = (lo - 1.0, hi + 1.0);
    }
    let plot = Rect::from_min_max(r.min + vec2(56.0, 6.0), r.max - vec2(6.0, 6.0));
    let y = |v: f64| plot.top() + (1.0 - (v - lo) / (hi - lo)) as f32 * plot.height();
    for v in [hi, (hi + lo) / 2.0, lo] {
        ui.painter().hline(plot.left()..=r.right(), y(v), Stroke::new(1.0, t.row_line));
        let at = pos2(r.left() + 4.0, y(v));
        ui.painter()
            .text(at, egui::Align2::LEFT_CENTER, significant(v, 5), egui::FontId::proportional(11.0), t.text_muted);
    }
    let x = |at: Instant| plot.right() - ((end - at).as_secs_f64() / GRAPH_SECONDS) as f32 * plot.width();
    let line: Vec<_> = samples.iter().filter(|(_, v)| v.is_finite()).map(|(at, v)| pos2(x(*at), y(*v))).collect();
    ui.painter().add(egui::Shape::line(line, Stroke::new(1.5, look_line(t.light))));
}

#[cfg(test)]
mod tests {
    use super::super::dronecan_host::tests::bus;
    use super::*;

    #[test]
    fn decodes_and_graphs_what_is_on_the_bus() {
        let (host, _node) = bus();
        let s = host.session().unwrap();
        let mut i = Inspector::default();
        i.poll(Some(&s));
        assert!(i.entries.iter().any(|e| e.node == 10 && e.type_name == "uavcan.protocol.NodeStatus"));
        i.pick((10, "uavcan.protocol.NodeStatus".into(), CanTransferKind::Message));
        i.graph = Some(vec!["uptime_sec".into()]);
        i.poll(Some(&s));
        assert_eq!(i.samples.len(), 1);
        i.pick((10, "uavcan.protocol.GetNodeInfo".into(), CanTransferKind::Response));
        assert!(i.samples.is_empty() && i.graph.is_none());
        i.poll(Some(&s));
        let d = i.data.as_ref().unwrap();
        let path = ["software_version", "major"].map(String::from);
        assert_eq!(field(&d.fields, &path).unwrap().number, Some(1.0), "a field in a field");
    }
}
