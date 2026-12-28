//! VEHICLE > DroneCAN > Parameters: a node's parameters: read, edit, write (saved to its flash),
//! reset to defaults, .param files, compare. What was read, and edits not yet written, are kept by
//! node until the next connection.

use mcs_ui::tr;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use egui::{self, Color32, Context, Id, RichText, Stroke, TextEdit, Ui, vec2};
use egui_extras::Column;
use mcs_dronecan::session::{CanNode, CanParam, CanParamValue};
use mcs_vehicle::params::{parse_param_file, write_param_file};

use super::dronecan_host::{Host, View};
use super::dronecan_look::{self as look, button, head, head_right};
use super::dronecan_text::{self as text, Difference, Edits, node_label};
use super::kit::{Look, ask_as, toolbar};
use mcs_ui::job::Job;
use mcs_ui::theme;
use mcs_ui::toast;

#[derive(Default)]
struct Kept {
    params: Vec<CanParam>,
    edits: Edits,
}

/// What a write did.
struct Written {
    /// As the node answered.
    got: Vec<CanParam>,
    /// The edits that were sent and taken.
    taken: Edits,
    total: usize,
    failed: Vec<String>,
    /// All of them again, after an ENABLE changed.
    again: Option<Result<Vec<CanParam>, String>>,
}

enum Done {
    Read(Result<Vec<CanParam>, String>),
    Written(Written),
    /// Saved to flash, or erased.
    Opcode(bool, Result<(), String>),
}

enum FileDone {
    Load(Vec<(String, f64)>),
    Compare(Vec<(String, f64)>),
    Saved,
    Closed,
}

/// The field being typed in.
struct Typing {
    name: String,
    text: String,
    /// The edit there was before (Escape).
    before: Option<CanParamValue>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask {
    Read,
    Write,
}

struct Comparison {
    rows: Vec<Difference>,
    take: BTreeSet<String>,
}

#[derive(Default)]
pub struct Params {
    pub node: Option<u8>,
    epoch: u64,
    kept: BTreeMap<u8, Kept>,
    /// Read it once nothing else is under way.
    wanted: bool,
    job: Job<Done>,
    /// Of the job: which node, on which connection, and what.
    of: (u8, u64),
    writing: Option<(Arc<AtomicUsize>, usize)>,
    reading: bool,
    file: Job<FileDone>,
    file_of: (u8, u64, &'static str),
    typing: Option<Typing>,
    asked: Option<(Ask, u8, Instant)>,
    compare: Option<Comparison>,
    selected: Option<String>,
    search: String,
    only_modified: bool,
    only_non_default: bool,
}

/// What the page tells this tab.
pub struct Now<'a> {
    pub host: &'a Arc<Host>,
    pub view: &'a View,
    pub nodes: &'a [CanNode],
    /// Some vehicle on the link is armed.
    pub armed: bool,
}

impl Now<'_> {
    /// Over MAVLink CAN, a flying vehicle's link is shared: ask first.
    fn shares_armed_link(&self) -> bool {
        self.armed && self.view.mavlink()
    }
}

/// Write `edits` (ENABLE last), then save them to the node's flash.
fn write(host: &Host, epoch: u64, node: u8, edits: &Edits, wrote: &AtomicUsize) -> Written {
    let names = text::write_order(edits);
    let mut w = Written {
        got: Vec::new(),
        taken: Edits::new(),
        total: names.len(),
        failed: Vec::new(),
        again: None,
    };
    for name in names {
        let want = &edits[&name];
        match host.session_of(epoch).and_then(|s| s.set_param(node, &name, want)) {
            Ok(got) => {
                if text::same(&got.value, want) {
                    w.taken.insert(name, want.clone());
                    wrote.store(w.taken.len(), Ordering::Relaxed);
                } else {
                    w.failed
                        .push(tr!("{name} (the node kept {keptValue})", name, keptValue = text::value(&got.value)));
                }
                w.got.push(got);
            }
            Err(e) => w.failed.push(format!("{name} ({e})")),
        }
    }
    if w.taken.is_empty() {
        return w;
    }
    // Kept by the node only once saved.
    if let Err(e) = host.session_of(epoch).and_then(|s| s.param_opcode(node, 0)) {
        w.failed.push(tr!("saving to flash ({error})", error = e));
    }
    if w.taken.keys().any(|n| text::is_enable(n)) {
        // It can add parameters.
        w.again = Some(host.session_of(epoch).and_then(|s| s.read_params(node, &host.params_flag())));
    }
    w
}

fn dialog() -> mcs_platform::FileDialog {
    mcs_platform::FileDialog::new().add_filter(mcs_ui::bidi::unmarked(tr!("Parameter file")), &["param", "parm"])
}

fn load() -> Result<Option<Vec<(String, f64)>>, String> {
    let Some(path) = dialog().pick_file() else {
        return Ok(None);
    };
    let named = |e: String| format!("{}: {e}", path.display());
    let file = std::fs::read_to_string(&path).map_err(|e| named(e.to_string()))?;
    parse_param_file(&file).map(Some).map_err(named)
}

impl Params {
    /// Show this node's, reading them unless they were read already.
    pub fn show(&mut self, node: Option<u8>, host: &Host) {
        if node == self.node {
            return;
        }
        if self.reading {
            // Nobody waits for the other node's any more.
            host.cancel_params();
        }
        self.wanted = node.is_some_and(|n| !self.kept.contains_key(&n));
        self.node = node;
        (self.typing, self.asked, self.compare, self.selected) = (None, None, None, None);
        self.search.clear();
        (self.only_modified, self.only_non_default) = (false, false);
    }

    /// `showing`: this tab is the one seen: only then a node just picked is read.
    pub fn poll(&mut self, ctx: &Context, now: &Now, showing: bool) {
        if self.epoch != now.view.epoch {
            // Another bus: its nodes are others.
            self.epoch = now.view.epoch;
            self.kept.clear();
            (self.node, self.wanted) = (None, false);
            (self.typing, self.asked, self.compare, self.selected) = (None, None, None, None);
        }
        if let Some(r) = self.job.take() {
            (self.reading, self.writing) = (false, None);
            let (node, epoch) = self.of;
            if epoch == self.epoch {
                self.done(ctx, &node_label(now.nodes, node), node, r);
            }
        }
        if let Some(r) = self.file.take() {
            let (node, epoch, what) = self.file_of;
            if epoch == self.epoch && self.node == Some(node) {
                self.file_done(ctx, &node_label(now.nodes, node), node, r);
            } else if let Err(e) = r {
                toast::bad(ctx, format!("{what}: {e}"));
            }
        }
        if showing && self.wanted && !self.job.busy() && now.view.connected() {
            self.wanted = false;
            self.request(ctx, now, Ask::Read);
        }
    }

    fn done(&mut self, ctx: &Context, label: &str, node: u8, r: Result<Done, String>) {
        match r {
            Err(e) => toast::bad(ctx, format!("{label}: {e}")),
            Ok(Done::Read(Ok(params))) => {
                if params.is_empty() {
                    toast::warn(ctx, tr!("{label} has no parameters", label));
                }
                if self.node == Some(node) {
                    self.typing = None;
                }
                self.kept.insert(node, Kept { params, edits: Edits::new() });
            }
            Ok(Done::Read(Err(e))) => {
                // Not one stopped because another node was picked.
                if self.node == Some(node) {
                    toast::bad(ctx, tr!("Reading {label}'s parameters: {error}", label, error = e));
                }
            }
            Ok(Done::Written(w)) => {
                let k = self.kept.entry(node).or_default();
                for got in w.got {
                    if let Some(p) = k.params.iter_mut().find(|p| p.name == got.name) {
                        *p = CanParam { index: p.index, ..got };
                    }
                }
                // An edit changed since it was sent stays one.
                k.edits.retain(|name, v| w.taken.get(name) != Some(v));
                let wrote = w.taken.len();
                if w.failed.is_empty() {
                    toast::info(
                        ctx,
                        tr!(
                            "{label}: wrote {n} parameter and saved it" | "{label}: wrote {n} parameters and saved them" % wrote,
                            label
                        ),
                    );
                } else {
                    toast::bad(
                        ctx,
                        tr!(
                            "{label}: wrote {wrote} of {total}. Not written: {notWritten}",
                            label,
                            wrote,
                            total = w.total,
                            notWritten = w.failed.join(", ")
                        ),
                    );
                }
                match w.again {
                    Some(Ok(params)) => k.params = params,
                    Some(Err(e)) => toast::bad(ctx, format!("{label}: {e}")),
                    None => {}
                }
            }
            Ok(Done::Opcode(_, Err(e))) => toast::bad(ctx, format!("{label}: {e}")),
            Ok(Done::Opcode(true, Ok(()))) => toast::info(ctx, tr!("{label}: parameters saved to flash", label)),
            Ok(Done::Opcode(false, Ok(()))) => {
                toast::info(ctx, tr!("{label}: parameters erased; restart it to get the defaults", label));
            }
        }
    }

    fn file_done(&mut self, ctx: &Context, label: &str, node: u8, r: Result<FileDone, String>) {
        let k = self.kept.entry(node).or_default();
        match r {
            Err(e) => toast::bad(ctx, format!("{}: {e}", self.file_of.2)),
            Ok(FileDone::Closed) => {}
            Ok(FileDone::Saved) => toast::info(ctx, tr!("Saved {label}'s parameters", label)),
            Ok(FileDone::Load(entries)) => {
                let r = text::from_file(&k.params, &entries);
                let n = r.edits.len();
                k.edits.extend(r.edits);
                self.typing = None;
                let mut note = tr!("{n} value differs and is ready to write (highlighted)" | "{n} values differ and are ready to write (highlighted)" % n);
                if r.unknown.is_empty() {
                    return toast::info(ctx, note);
                }
                let first = r.unknown.iter().take(12).cloned().collect::<Vec<_>>().join(", ");
                let more = if r.unknown.len() > 12 { " …" } else { "" };
                note += &format!("; {}", tr!("not on this node: {unknown}", unknown = format!("{first}{more}")));
                toast::warn(ctx, note);
            }
            Ok(FileDone::Compare(entries)) => {
                let rows = text::compare(&k.params, &k.edits, &entries);
                let take = rows.iter().filter(|r| r.current.is_some()).map(|r| r.name.clone()).collect();
                self.compare = Some(Comparison { rows, take });
            }
        }
    }

    /// Do it, or ask first.
    fn request(&mut self, ctx: &Context, now: &Now, what: Ask) {
        let Some(node) = self.node else {
            return;
        };
        if now.shares_armed_link() {
            self.asked = Some((what, node, Instant::now()));
        } else {
            self.start(ctx, now, what);
        }
    }

    fn start(&mut self, ctx: &Context, now: &Now, what: Ask) {
        let Some(node) = self.node.filter(|_| !self.job.busy() && now.view.connected()) else {
            return;
        };
        let (host, epoch) = (now.host.clone(), self.epoch);
        match what {
            Ask::Read => {
                let flag = host.params_flag();
                self.reading = true;
                self.job.start(ctx, "dronecan params", move || {
                    Ok(Done::Read(host.session_of(epoch).and_then(|s| s.read_params(node, &flag))))
                });
            }
            Ask::Write => {
                let edits = self.kept.get(&node).map(|k| k.edits.clone()).unwrap_or_default();
                if edits.is_empty() {
                    return;
                }
                let wrote = Arc::new(AtomicUsize::new(0));
                self.writing = Some((wrote.clone(), edits.len()));
                self.job
                    .start(ctx, "dronecan params", move || Ok(Done::Written(write(&host, epoch, node, &edits, &wrote))));
            }
        }
        self.of = (node, epoch);
    }

    fn opcode(&mut self, ctx: &Context, now: &Now, node: u8, save: bool) {
        let (host, epoch) = (now.host.clone(), self.epoch);
        self.of = (node, epoch);
        self.job.start(ctx, "dronecan params", move || {
            let r = host.session_of(epoch).and_then(|s| s.param_opcode(node, u8::from(!save)));
            Ok(Done::Opcode(save, r))
        });
    }

    fn with_file(&mut self, ctx: &Context, node: u8, what: &'static str, work: impl FnOnce() -> Result<FileDone, String> + Send + 'static) {
        self.file_of = (node, self.epoch, what);
        self.file.start(ctx, "dronecan param file", work);
    }

    pub fn ui(&mut self, ui: &mut Ui, now: &Now) {
        toolbar(ui, |ui| self.bar(ui, now));
        self.status(ui, now);
        self.table(ui);
        self.question(ui, now);
        self.comparison(ui);
    }

    fn bar(&mut self, ui: &mut Ui, now: &Now) {
        let ctx = ui.ctx().clone();
        let label = |id: u8| match now.nodes.iter().any(|n| n.id == id) {
            true => node_label(now.nodes, id),
            false => tr!("Node {node} (gone)", node = id),
        };
        let mut pick = self.node;
        egui::ComboBox::from_id_salt("dronecan node")
            .selected_text(self.node.map_or(tr!("Node…").into(), label))
            .width(220.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut pick, None, tr!("Node…"));
                for n in now.nodes {
                    ui.selectable_value(&mut pick, Some(n.id), node_label(now.nodes, n.id));
                }
            })
            .response
            .on_hover_text(tr!("The node whose parameters are shown"));
        self.show(pick, now.host);

        let node = self.node;
        let (read, edits) = node.and_then(|n| self.kept.get(&n)).map_or((0, 0), |k| (k.params.len(), k.edits.len()));
        let busy = self.reading || self.writing.is_some();
        let on = now.view.connected() && node.is_some() && !self.job.busy();
        if button(ui, tr!("⟳ Refresh"), Look::Plain, on, tr!("Read every parameter of the node")) {
            self.request(&ctx, now, Ask::Read);
        }
        let write = match &self.writing {
            Some((wrote, total)) => tr!(
                "Writing {writtenSoFar} / {writeTotal}",
                writtenSoFar = wrote.load(Ordering::Relaxed),
                writeTotal = total
            ),
            None if edits > 0 => tr!("⇪ Write ({pendingCount})", pendingCount = edits),
            None => tr!("⇪ Write").into(),
        };
        let hint = tr!("Write the highlighted changes (ENABLE parameters last), then save them to the node's flash");
        if look::sized(ui, &write, tr!("Writing 888 / 888"), Look::Primary, on && edits > 0, hint) {
            self.request(&ctx, now, Ask::Write);
        }
        if button(
            ui,
            tr!("discard parameter changes" => "Discard"),
            Look::Plain,
            edits > 0 && !busy,
            tr!("Forget all unwritten changes"),
        ) {
            self.typing = None;
            if let Some(k) = node.and_then(|n| self.kept.get_mut(&n)) {
                k.edits.clear();
            }
        }
        ui.separator();
        let files = !busy && read > 0 && !self.file.busy();
        let node_or_0 = node.unwrap_or(0);
        if button(
            ui,
            tr!("Load from file"),
            Look::Plain,
            files,
            tr!("Load a .param file: its values become changes to write"),
        ) {
            self.with_file(&ctx, node_or_0, tr!("Load from file"), || Ok(load()?.map_or(FileDone::Closed, FileDone::Load)));
        }
        if button(
            ui,
            tr!("Save to file"),
            Look::Plain,
            files,
            tr!("Save the shown values to a .param file (text parameters are left out)"),
        ) {
            self.save(&ctx, now.nodes, node_or_0);
        }
        if button(
            ui,
            tr!("Compare"),
            Look::Plain,
            files,
            tr!("Compare with a .param file and pick values to take"),
        ) {
            self.with_file(&ctx, node_or_0, tr!("Compare"), || Ok(load()?.map_or(FileDone::Closed, FileDone::Compare)));
        }
        ui.separator();
        if button(
            ui,
            tr!("Commit to flash"),
            Look::Plain,
            on,
            tr!("Save the node's parameters to its flash (Write does this too)"),
        ) {
            self.opcode(&ctx, now, node_or_0, true);
        }
        let hint = tr!("Erase the node's saved parameters: it starts with its defaults after a restart");
        let id = ("dronecan reset", node, self.epoch);
        if ask_as(
            ui,
            "canParamsReset",
            id,
            tr!("Reset to defaults"),
            tr!("Erase them?"),
            Look::Danger,
            (!on).then_some(hint),
            hint,
        ) {
            self.opcode(&ctx, now, node_or_0, false);
        }
        ui.separator();
        ui.add(TextEdit::singleline(&mut self.search).hint_text(tr!("Search names…")).desired_width(152.0));
        look::check(ui, &mut self.only_modified, tr!("Modified"), tr!("Only parameters with unwritten changes"));
        look::check(
            ui,
            &mut self.only_non_default,
            tr!("Non-default"),
            tr!("Only parameters that differ from the node's default"),
        );
    }

    fn save(&mut self, ctx: &Context, nodes: &[CanNode], node: u8) {
        let Some(k) = self.kept.get(&node) else {
            return;
        };
        let content = write_param_file(&text::to_file(&k.params, &k.edits));
        let name = nodes.iter().find(|n| n.id == node).and_then(|n| n.name.clone());
        let mut base = String::new();
        for c in name.unwrap_or_else(|| format!("node{node}")).chars() {
            if c.is_ascii_alphanumeric() || "_.-".contains(c) {
                base.push(c);
            } else if !base.ends_with('_') {
                base.push('_');
            }
        }
        self.with_file(ctx, node, tr!("Save to file"), move || {
            let Some(path): Option<PathBuf> = dialog().set_file_name(format!("{base}.param")).save_file() else {
                return Ok(FileDone::Closed);
            };
            std::fs::write(&path, content).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(FileDone::Saved)
        });
    }

    fn shown(&self) -> Vec<CanParam> {
        let Some(k) = self.node.and_then(|n| self.kept.get(&n)) else {
            return Vec::new();
        };
        let q = self.search.trim().to_lowercase();
        // The one being typed in stays, whatever its value becomes.
        let typing = |p: &CanParam| self.typing.as_ref().is_some_and(|t| t.name == p.name);
        let fits = |p: &&CanParam| {
            (q.is_empty() || p.name.to_lowercase().contains(&q))
                && (!self.only_modified || k.edits.contains_key(&p.name) || typing(p))
                && (!self.only_non_default || text::non_default(p))
        };
        k.params.iter().filter(fits).cloned().collect()
    }

    fn status(&mut self, ui: &mut Ui, now: &Now) {
        let label = self.node.map(|n| node_label(now.nodes, n)).unwrap_or_default();
        let all = self.node.and_then(|n| self.kept.get(&n)).map_or(0, |k| k.params.len());
        look::status(ui, Color32::TRANSPARENT, |ui| {
            if self.reading && self.node == Some(self.of.0) {
                let read = now.view.session.as_ref().and_then(|s| s.param_read.as_ref());
                ui.label(match read.filter(|r| Some(r.node) == self.node) {
                    Some(r) => tr!("Reading {label}… {n} parameter" | "Reading {label}… {n} parameters" % r.done, label),
                    None => tr!("Reading {label}…", label),
                });
                if ui.button(tr!("Cancel")).clicked() {
                    now.host.cancel_params();
                }
            } else if all > 0 {
                let mut s = tr!("{n} parameter of {label}" | "{n} parameters of {label}" % all, label);
                if !self.search.is_empty() || self.only_modified || self.only_non_default {
                    s += &format!(" · {}", tr!("{shownCount} shown", shownCount = self.shown().len()));
                }
                ui.label(s);
            } else {
                ui.weak(match self.node {
                    None => tr!("Pick a node (or double-click one on the Nodes tab)."),
                    Some(_) if now.view.connected() => tr!("Refresh to read its parameters."),
                    Some(_) => tr!("Not connected."),
                });
            }
        });
    }

    fn edit(&mut self, p: &CanParam, v: Option<CanParamValue>) {
        let Some(k) = self.node.and_then(|n| self.kept.get_mut(&n)) else {
            return;
        };
        match v {
            Some(v) if !text::same(&p.value, &v) => k.edits.insert(p.name.clone(), v),
            _ => k.edits.remove(&p.name),
        };
    }

    fn table(&mut self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        let rows = self.shown();
        let heads = vec![
            head(tr!("Name"), Column::exact(290.0)),
            head(tr!("Value"), Column::exact(164.0)),
            head_right(tr!("default value" => "Default"), Column::exact(115.0)),
            head_right(tr!("minimum value" => "Min"), Column::exact(115.0)),
            head_right(tr!("maximum value" => "Max"), Column::exact(115.0)),
        ];
        let mut drawn = false;
        look::table(ui, "dronecan params", heads, rows.len(), true, |mut row| {
            let Some(p) = rows.get(row.index()) else { return };
            let edited = self.node.and_then(|n| self.kept.get(&n)?.edits.get(&p.name)).cloned();
            row.set_selected(self.selected.as_ref() == Some(&p.name));
            let fill = |ui: &Ui| {
                if edited.is_some() {
                    ui.painter()
                        .rect_filled(ui.max_rect().expand2(vec2(8.0, 0.0)), 0.0, t.warn.gamma_multiply(0.16));
                }
            };
            row.col(|ui| {
                fill(ui);
                ui.add(
                    egui::Label::new(RichText::new(&p.name).monospace().size(look::SMALL))
                        .selectable(false)
                        .extend(),
                );
            });
            row.col(|ui| {
                fill(ui);
                let v = edited.as_ref().unwrap_or(&p.value);
                let border = match () {
                    () if text::out_of_range(p, v) => t.danger,
                    () if edited.is_some() => t.warn,
                    () => t.border,
                };
                drawn |= self.value(ui, p, v, edited.clone(), border);
            });
            let non_default = text::non_default(p);
            for (s, color) in [
                (text::value(&p.default), if non_default { t.accent } else { t.text_muted }),
                (p.min.map(text::number).unwrap_or_default(), t.text_muted),
                (p.max.map(text::number).unwrap_or_default(), t.text_muted),
            ] {
                row.col(|ui| {
                    fill(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(s).color(color)).selectable(false).extend());
                    });
                });
            }
            if row.response().clicked() {
                self.selected = Some(p.name.clone());
            }
        });
        // Scrolled away or left: what was typed is an edit already.
        if !drawn {
            self.typing = None;
        }
    }

    /// The field of a value; whether it is being typed in. Each valid text is an edit at once, so
    /// that Write takes what is seen; Escape takes it back.
    fn value(&mut self, ui: &mut Ui, p: &CanParam, v: &CanParamValue, edited: Option<CanParamValue>, border: Color32) -> bool {
        let is_text = matches!(v, CanParamValue::String(_));
        match v {
            CanParamValue::Empty => {
                ui.weak(tr!("(empty)"));
                return false;
            }
            CanParamValue::Boolean(b) => {
                let mut b = *b;
                if ui.checkbox(&mut b, "").changed() {
                    self.edit(p, Some(CanParamValue::Boolean(b)));
                }
                return false;
            }
            _ => {}
        }
        let id = Id::unique("dronecan value").with((self.node, &p.name));
        let mine = self.typing.as_ref().is_some_and(|t| t.name == p.name);
        let mut s = match &self.typing {
            Some(t) if mine => t.text.clone(),
            _ => text::value(v),
        };
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, border);
        let field = TextEdit::singleline(&mut s).id(id).desired_width(f32::INFINITY);
        let mut r = ui.add(field.margin(vec2(4.0, 1.0)));
        if !is_text && (p.min.is_some() || p.max.is_some()) {
            let end = |n: Option<f64>| n.map_or("…".into(), text::number);
            r = r.on_hover_text(format!("{} … {}", end(p.min), end(p.max)));
        }
        if r.gained_focus() {
            self.selected = Some(p.name.clone());
            self.typing = Some(Typing {
                name: p.name.clone(),
                text: s.clone(),
                before: edited,
            });
            if !is_text {
                let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
                let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(s.chars().count()));
                state.cursor.set_char_range(Some(all));
                state.store(ui.ctx(), id);
            }
            return true;
        }
        let Some(t) = self.typing.as_mut().filter(|t| t.name == p.name) else {
            return false;
        };
        let before = t.before.clone();
        if r.changed() {
            t.text.clone_from(&s);
            let new = if is_text {
                Some(CanParamValue::String(s))
            } else {
                s.trim().replace(',', ".").parse().ok().and_then(|n| text::number_as(p, n))
            };
            self.edit(p, new.or(before.clone()));
        }
        if r.lost_focus() {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.edit(p, before);
            }
            self.typing = None;
            return false;
        }
        true
    }

    /// "The vehicle is armed…": asked before what loads its link.
    fn question(&mut self, ui: &mut Ui, now: &Now) {
        let Some((what, node, since)) = self.asked else {
            return;
        };
        let label = node_label(now.nodes, node);
        let n = self.kept.get(&node).map_or(0, |k| k.edits.len());
        let doing = match what {
            Ask::Read => tr!("Read every parameter of {label}", label),
            Ask::Write => tr!("Write {n} parameter to {label}" | "Write {n} parameters to {label}" % n, label),
        };
        let r = egui::Modal::new(Id::unique("dronecan armed")).show(ui.ctx(), |ui| {
            ui.set_max_width(420.0);
            ui.label(RichText::new("DroneCAN").font(theme::bold(14.0)));
            ui.add_space(6.0);
            ui.label(tr!("The vehicle is armed and MAVLink CAN shares its link. {what} anyway?", what = doing));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                // Not by the second click of a double-click.
                let yes = ui.add_enabled(since.elapsed() > Duration::from_millis(400), egui::Button::new(tr!("Yes")));
                (yes.clicked(), ui.button(tr!("No")).clicked())
            })
            .inner
        });
        ui.ctx().request_repaint_after(Duration::from_millis(400));
        if r.inner.0 || r.inner.1 || r.should_close() {
            self.asked = None;
        }
        if r.inner.0 {
            self.start(ui.ctx(), now, what);
        }
    }

    fn comparison(&mut self, ui: &mut Ui) {
        let Some(c) = &mut self.compare else {
            return;
        };
        let t = theme::of(ui.ctx());
        let can_take = |c: &Comparison| c.rows.iter().filter(|r| r.current.is_some()).map(|r| r.name.clone()).collect();
        let r = egui::Modal::new(Id::unique("dronecan compare")).show(ui.ctx(), |ui| {
            ui.set_width(560.0);
            let n = c.rows.len();
            ui.label(RichText::new(tr!("Compare Params: {n} difference" | "Compare Params: {n} differences" % n)).font(theme::bold(14.0)));
            if n == 0 {
                look::nothing(ui, tr!("The file matches the shown values."));
            } else {
                let heads = vec![
                    head("", Column::exact(18.0)),
                    head(tr!("Name"), Column::exact(210.0)),
                    head(tr!("current value" => "Current"), Column::exact(110.0)),
                    head(tr!("File"), Column::exact(110.0)),
                ];
                ui.allocate_ui(vec2(560.0, (ui.ctx().content_rect().height() - 180.0).clamp(80.0, 480.0)), |ui| {
                    look::table(ui, "dronecan compare", heads, n, true, |mut row| {
                        let Some(d) = c.rows.get(row.index()) else { return };
                        let mut on = c.take.contains(&d.name);
                        let mut flip = false;
                        row.col(|ui| {
                            flip = ui.add_enabled(d.current.is_some(), egui::Checkbox::without_text(&mut on)).changed();
                        });
                        let color = if d.current.is_some() { t.text } else { t.text_muted };
                        let current = d.current.map_or(tr!("not on node").into(), text::number);
                        for s in [d.name.clone(), current, text::number(d.file)] {
                            look::cell(&mut row, RichText::new(s).color(color));
                        }
                        flip |= row.response().clicked() && d.current.is_some();
                        if flip && !c.take.remove(&d.name) {
                            c.take.insert(d.name.clone());
                        }
                    });
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(tr!("select all" => "All")).clicked() {
                    c.take = can_take(c);
                }
                if ui.button(tr!("select none" => "None")).clicked() {
                    c.take.clear();
                }
                let take = tr!("Take {n} value from file" | "Take {n} values from file" % c.take.len());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let widest = tr!("Take {n} value from file" | "Take {n} values from file" % c.rows.len());
                    let taken = look::sized(ui, &take, &widest, Look::Primary, !c.take.is_empty(), "");
                    (taken, ui.button(tr!("Cancel")).clicked())
                })
                .inner
            })
            .inner
        });
        if !(r.inner.0 || r.inner.1 || r.should_close()) {
            return;
        }
        let c = self.compare.take();
        if let (true, Some(c), Some(k)) = (r.inner.0, c, self.node.and_then(|n| self.kept.get_mut(&n))) {
            let taken: Vec<_> = c.rows.into_iter().filter(|d| c.take.contains(&d.name)).map(|d| (d.name, d.file)).collect();
            k.edits.extend(text::from_file(&k.params, &taken).edits);
            self.typing = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::{Event, Modifiers, PointerButton};
    use mcs_dronecan::fake::{FakeNode, FakeParam};

    use super::super::dronecan::tests::draw;
    use super::super::dronecan_host::tests::{bus, plug, until};
    use super::*;

    struct Bench {
        ctx: Context,
        host: Arc<Host>,
        node: FakeNode,
        params: Params,
        armed: bool,
    }

    impl Bench {
        fn new() -> Self {
            let (host, node) = bus();
            let enable = FakeParam {
                name: "LED_ENABLE".into(),
                value: CanParamValue::Integer(0),
                default: CanParamValue::Integer(0),
            };
            node.params.lock().unwrap().insert(0, enable);
            Self {
                ctx: Context::default(),
                host,
                node,
                params: Params::default(),
                armed: false,
            }
        }

        fn with(&mut self, f: impl FnOnce(&mut Params, &Context, &Now)) {
            let view = self.host.view();
            let nodes = view.session.as_ref().map(|s| s.nodes.clone()).unwrap_or_default();
            let now = Now {
                host: &self.host,
                view: &view,
                nodes: &nodes,
                armed: self.armed,
            };
            f(&mut self.params, &self.ctx, &now);
        }

        fn poll(&mut self) {
            self.with(|p, ctx, now| p.poll(ctx, now, true));
        }

        fn settle(&mut self) {
            let end = Instant::now() + Duration::from_secs(15);
            self.poll();
            while self.params.job.busy() {
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_millis(5));
                self.poll();
            }
        }

        fn pick(&mut self) {
            self.poll();
            let host = self.host.clone();
            self.params.show(Some(10), &host);
        }

        fn set(&mut self, name: &str, v: CanParamValue) {
            let p = self.params.kept[&10].params.iter().find(|p| p.name == name).unwrap().clone();
            self.params.edit(&p, Some(v));
        }

        fn on_node(&self, name: &str) -> CanParamValue {
            let all = self.node.params.lock().unwrap();
            all.iter().find(|p| p.name == name).unwrap().value.clone()
        }
    }

    #[test]
    fn reads_writes_and_saves() {
        let mut b = Bench::new();
        b.pick();
        b.settle();
        assert_eq!(b.params.kept[&10].params.len(), 6);
        b.set("LED_ENABLE", CanParamValue::Integer(1));
        b.set("GPS_TYPE", CanParamValue::Integer(500));
        b.set("MAG_SCALE", CanParamValue::Real(1.25));
        b.set("LED_ON", CanParamValue::Boolean(true));
        assert_eq!(b.params.kept[&10].edits.len(), 3, "the value it has is no edit");
        // One added by the feature turned on shows once they are read again.
        let new = FakeParam {
            name: "LED_NEW".into(),
            value: CanParamValue::Integer(3),
            default: CanParamValue::Integer(3),
        };
        b.node.params.lock().unwrap().push(new);
        b.with(|p, ctx, now| p.request(ctx, now, Ask::Write));
        b.settle();
        assert_eq!(b.on_node("LED_ENABLE"), CanParamValue::Integer(1));
        assert_eq!(b.on_node("MAG_SCALE"), CanParamValue::Real(1.25));
        assert_eq!(b.node.log.lock().unwrap().saved, 1);
        let k = &b.params.kept[&10];
        assert_eq!(k.params.len(), 7);
        assert_eq!(k.edits.keys().collect::<Vec<_>>(), ["GPS_TYPE"], "the node kept 100: still to write");
        let said = toast::texts(&b.ctx).join("\n");
        assert!(said.contains("wrote 2 of 3. Not written: GPS_TYPE (the node kept 100)"), "{said}");
    }

    #[test]
    fn asks_first_while_armed() {
        let mut b = Bench::new();
        b.armed = true;
        b.pick();
        b.poll();
        assert!(!b.params.job.busy() && b.params.kept.is_empty(), "nothing read unasked");
        assert_eq!(b.params.asked.map(|a| a.0), Some(Ask::Read));
        b.params.asked = None;
        b.poll();
        assert!(b.params.asked.is_none(), "no means no");
        b.with(|p, ctx, now| p.start(ctx, now, Ask::Read));
        b.settle();
        b.set("GPS_TYPE", CanParamValue::Integer(2));
        b.with(|p, ctx, now| p.request(ctx, now, Ask::Write));
        assert!(!b.params.job.busy());
        assert_eq!(b.params.asked.map(|a| a.0), Some(Ask::Write));
        assert_eq!(b.on_node("GPS_TYPE"), CanParamValue::Integer(1));
    }

    #[test]
    fn another_connection_forgets_the_last_ones_edits() {
        let mut b = Bench::new();
        b.pick();
        b.settle();
        b.set("GPS_TYPE", CanParamValue::Integer(2));
        let epoch = b.params.epoch;
        b.host.stop();
        b.node = plug(&b.host);
        let w = write(&b.host, epoch, 10, &b.params.kept[&10].edits.clone(), &AtomicUsize::new(0));
        assert!(w.taken.is_empty(), "a write begun on the old bus never reaches the new one");
        assert_eq!(b.on_node("GPS_TYPE"), CanParamValue::Integer(1));
        b.poll();
        assert!(b.params.kept.is_empty() && b.params.node.is_none());
        until("still there", || b.host.view().connected());
    }

    #[test]
    fn files_become_edits() {
        let mut b = Bench::new();
        b.pick();
        b.settle();
        let entries = vec![("GPS_TYPE".to_string(), 17.0), ("NOT_HERE".to_string(), 1.0)];
        b.params.file_done(&b.ctx.clone(), "10", 10, Ok(FileDone::Compare(entries.clone())));
        let c = b.params.compare.take().unwrap();
        assert_eq!((c.rows.len(), c.take.len()), (2, 1));
        // Taken in its dialog: the one the node has.
        b.params.compare = Some(c);
        let ctx = b.ctx.clone();
        theme::set_fonts(&ctx);
        let mut time = 0.0;
        let mut frame = |b: &mut Bench, events| {
            time += 0.5;
            draw(&ctx, time, events, |ui| b.params.comparison(ui))
        };
        frame(&mut b, vec![]);
        let seen = frame(&mut b, vec![]);
        let at = |text: &str| seen.iter().find(|(t, _)| t == text).unwrap_or_else(|| panic!("no {text}")).1.center();
        at("not on node");
        let pos = at("Take 1 value from file");
        frame(&mut b, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
            frame(
                &mut b,
                vec![Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }],
            );
        }
        assert!(b.params.compare.is_none());
        assert_eq!(b.params.kept[&10].edits.len(), 1);
        b.params.kept.get_mut(&10).unwrap().edits.clear();
        b.params.file_done(&b.ctx.clone(), "10", 10, Ok(FileDone::Load(entries)));
        assert_eq!(b.params.kept[&10].edits["GPS_TYPE"], CanParamValue::Integer(17));
        assert_eq!(b.on_node("GPS_TYPE"), CanParamValue::Integer(1), "nothing is written by loading");
        assert!(toast::texts(&b.ctx)[0].contains("not on this node: NOT_HERE"));
    }
}
