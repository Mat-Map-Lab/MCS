//! VEHICLE > DroneCAN > Stats, Debug log, Filter.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{self, Align2, Context, Rect, RichText, Sense, TextEdit, Ui, UiBuilder, vec2};
use egui_extras::Column;
use mcs_dronecan::session::{CanLogEntry, CanLogLevel, CanNode, CanStatsRow, Session};

use super::dronecan_host::{Host, MessageType, message_types};
use super::dronecan_inspect::due;
use super::dronecan_look::{self as look, SMALL, button, head, head_right};
use super::dronecan_text::{node_label, number};
use super::kit::{Look, toolbar};
use mcs_ui::job::Job;
use mcs_ui::theme;
use mcs_ui::toast;

#[derive(Default)]
pub struct Stats {
    rows: Vec<CanStatsRow>,
    at: Option<Instant>,
}

impl Stats {
    pub fn poll(&mut self, session: Option<&Session>) {
        if let Some(s) = session
            && due(&mut self.at, Duration::from_secs(1))
        {
            self.rows = s.stats();
        }
    }

    /// A table per kind (CanStats, Stats): a row per node / interface, a column per counter.
    pub fn ui(&self, ui: &mut Ui, connected: bool, nodes: &[CanNode]) {
        if self.rows.is_empty() {
            return look::nothing(
                ui,
                if connected {
                    tr!("No node has sent dronecan.protocol.CanStats or Stats yet (ArduPilot peripherals send them every few seconds).")
                } else {
                    tr!("Connect to see the bus counters.")
                },
            );
        }
        let kinds: BTreeSet<&str> = self.rows.iter().map(|r| r.kind.as_str()).collect();
        let t = theme::of(ui.ctx());
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for kind in kinds {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(look::strong(format!("dronecan.protocol.{kind}")).color(t.text_muted));
                });
                let rows: Vec<_> = self.rows.iter().filter(|r| r.kind == kind).collect();
                let mut columns: Vec<&str> = Vec::new();
                for (name, _) in rows.iter().flat_map(|r| &r.fields) {
                    if !columns.contains(&name.as_str()) {
                        columns.push(name);
                    }
                }
                let interface = kind == "CanStats";
                let mut heads = vec![head(tr!("Node"), Column::auto().at_least(120.0))];
                if interface {
                    heads.push(head(tr!("Interface"), Column::auto()));
                }
                heads.extend(columns.iter().map(|c| head(*c, Column::auto())));
                look::table(ui, kind, heads, rows.len(), false, |mut row| {
                    let Some(r) = rows.get(row.index()) else { return };
                    look::cell(&mut row, node_label(nodes, r.node));
                    if interface {
                        look::cell_right(&mut row, r.interface.map(|i| i.to_string()).unwrap_or_default());
                    }
                    for c in &columns {
                        let v = r.fields.iter().find(|(n, _)| n == c);
                        look::cell_right(&mut row, v.map(|(_, v)| number(*v)).unwrap_or_default());
                    }
                });
            }
        });
    }
}

#[derive(Default)]
pub struct DebugLog {
    /// Messages up to this time are hidden.
    cleared: Option<f64>,
}

fn level(l: CanLogLevel) -> Msg {
    match l {
        CanLogLevel::Debug => msg!("log level" => "debug"),
        CanLogLevel::Info => msg!("log level" => "info"),
        CanLogLevel::Warning => msg!("log level" => "warning"),
        CanLogLevel::Error => msg!("log level" => "error"),
    }
}

impl DebugLog {
    /// `log`: newest first.
    pub fn ui(&mut self, ui: &mut Ui, log: &[CanLogEntry], nodes: &[CanNode]) {
        let t = theme::of(ui.ctx());
        let shown: Vec<_> = log.iter().filter(|e| self.cleared.is_none_or(|c| e.at > c)).collect();
        toolbar(ui, |ui| {
            let any = !shown.is_empty();
            if button(ui, tr!("clear the list" => "Clear"), Look::Plain, any, tr!("Hide the messages shown so far")) {
                self.cleared = log.first().map(|e| e.at);
            }
            if button(ui, tr!("Copy"), Look::Plain, any, tr!("Copy the messages as text")) {
                let line = |e: &&CanLogEntry| format!("{:.1}\t{}\t{}\t{}\t{}", e.at, e.node, level(e.level).english(), e.source, e.text);
                ui.ctx().copy_text(shown.iter().map(line).collect::<Vec<_>>().join("\n"));
            }
            ui.weak(tr!("The last 100 messages, newest first"));
        });
        if shown.is_empty() {
            return look::nothing(ui, tr!("No messages."));
        }
        let heads = vec![
            head_right(tr!("Time (s)"), Column::exact(64.0)),
            head(tr!("Node"), Column::auto().at_least(120.0)),
            head(tr!("log level" => "Level"), Column::exact(60.0)),
            head(tr!("log source" => "Source"), Column::auto().at_least(80.0)),
            head(tr!("Text"), Column::remainder().at_least(300.0)),
        ];
        look::table(ui, "dronecan log", heads, shown.len(), true, |mut row| {
            let Some(e) = shown.get(row.index()) else { return };
            look::cell_right(&mut row, format!("{:.1}", e.at));
            look::cell(&mut row, node_label(nodes, e.node));
            let color = match e.level {
                CanLogLevel::Error => look::tone(t, look::BAD),
                CanLogLevel::Warning => look::tone(t, look::WARN),
                _ => t.text,
            };
            look::cell(&mut row, RichText::new(level(e.level).tr()).color(color));
            look::cell(&mut row, e.source.as_str());
            row.col(|ui| {
                ui.add(egui::Label::new(&e.text).selectable(true).extend());
            });
        });
    }
}

/// MAVLink CAN: which messages the autopilot forwards.
#[derive(Default)]
pub struct Filter {
    epoch: u64,
    types: Vec<MessageType>,
    listing: Job<Vec<MessageType>>,
    chosen: BTreeSet<u16>,
    search: String,
    job: Job<Option<usize>>,
}

impl Filter {
    pub fn poll(&mut self, ctx: &Context, epoch: u64) {
        if self.epoch != epoch {
            self.epoch = epoch;
            self.chosen.clear();
        }
        if let Some(Ok(types)) = self.listing.take() {
            self.types = types;
        }
        match self.job.take() {
            None => {}
            Some(Ok(None)) => toast::info(ctx, tr!("The autopilot now forwards everything")),
            Some(Ok(Some(n))) => toast::info(
                ctx,
                tr!("The autopilot now forwards {n} message type" | "The autopilot now forwards {n} message types" % n),
            ),
            Some(Err(e)) => toast::bad(ctx, tr!("Filter: {error}", error = e)),
        }
    }

    fn apply(&mut self, ctx: &Context, host: &Arc<Host>, ids: Option<Vec<u16>>) {
        let host = host.clone();
        self.job.start(ctx, "dronecan filter", move || {
            let n = ids.as_ref().map(Vec::len);
            host.set_filter(ids).map(|()| n)
        });
    }

    pub fn ui(&mut self, ui: &mut Ui, host: &Arc<Host>, connected: bool, filter: Option<&[u16]>) {
        let ctx = ui.ctx().clone();
        if self.types.is_empty() && !self.listing.busy() {
            self.listing.start(&ctx, "dronecan types", || Ok(message_types()));
        }
        toolbar(ui, |ui| {
            let on = connected && !self.job.busy();
            let hint = tr!("Forward only the ticked message types (and service calls), to save link bandwidth");
            if button(ui, tr!("Forward ticked only"), Look::Primary, on && !self.chosen.is_empty(), hint) {
                self.apply(&ctx, host, Some(self.chosen.iter().copied().collect()));
            }
            if button(ui, tr!("Forward everything"), Look::Plain, on, tr!("Forward every frame")) {
                self.chosen.clear();
                self.apply(&ctx, host, None);
            }
            ui.separator();
            ui.add(
                TextEdit::singleline(&mut self.search)
                    .hint_text(tr!("Search message types…"))
                    .desired_width(232.0),
            );
            ui.weak(match filter {
                Some(ids) => tr!("Filter on: {n} type" | "Filter on: {n} types" % ids.len()),
                None => tr!("No filter: everything is forwarded").into(),
            });
        });
        let q = self.search.trim().to_lowercase();
        let shown: Vec<_> = self.types.iter().filter(|t| t.name.to_lowercase().contains(&q)).collect();
        let t = theme::of(ui.ctx());
        let columns = ((ui.available_width() - 20.0) / 372.0).floor().max(1.0) as usize;
        let width = (ui.available_width() - 20.0) / columns as f32 - 12.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(6.0);
        let area = egui::ScrollArea::vertical().auto_shrink(false);
        area.show_rows(ui, 22.0, shown.len().div_ceil(columns), |ui, rows| {
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0 * rows.len() as f32), Sense::hover());
            for (i, ty) in shown.iter().skip(rows.start * columns).take(rows.len() * columns).enumerate() {
                let (x, y) = ((i % columns) as f32, (i / columns) as f32);
                let at = area.min + vec2(10.0 + x * (width + 12.0), y * 22.0);
                let cell = Rect::from_min_size(at, vec2(width, 22.0));
                let id = ty.id.to_string();
                let font = egui::FontId::proportional(SMALL);
                let id = ui.painter().text(cell.right_center(), Align2::RIGHT_CENTER, id, font, t.text_muted);
                let mut on = self.chosen.contains(&ty.id);
                let name = RichText::new(&ty.name).monospace().size(SMALL).color(t.text);
                let place = UiBuilder::new().max_rect(cell.with_max_x(id.left() - 6.0)).id_salt(ty.id);
                ui.scope_builder(place.layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                    ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                    if ui.checkbox(&mut on, name).changed() && !self.chosen.remove(&ty.id) {
                        self.chosen.insert(ty.id);
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::dronecan::tests::draw;
    use super::*;

    #[test]
    fn a_table_per_kind_of_counters() {
        let row = |kind: &str, interface, name: &str| CanStatsRow {
            node: 10,
            kind: kind.into(),
            interface,
            fields: vec![(name.into(), 1234.0)],
        };
        let stats = Stats {
            rows: vec![
                row("CanStats", Some(0), "tx_requests"),
                row("CanStats", Some(1), "tx_requests"),
                row("Stats", None, "rx_frames"),
            ],
            at: None,
        };
        let ctx = Context::default();
        theme::set_fonts(&ctx);
        draw(&ctx, 0.0, vec![], |ui| stats.ui(ui, true, &[]));
        let seen = draw(&ctx, 0.5, vec![], |ui| stats.ui(ui, true, &[]));
        let times = |text: &str| seen.iter().filter(|(t, _)| t == text).count();
        assert_eq!([times("dronecan.protocol.CanStats"), times("dronecan.protocol.Stats")], [1, 1]);
        assert_eq!([times("tx_requests"), times("rx_frames"), times("Interface"), times("1234")], [1, 1, 1, 3]);
    }
}
