//! SETTINGS > Online services > Parameter dictionaries (src/system/ParamDocsSettings.tsx,
//! ParamDictDialog.tsx, paramDictFile.ts): ArduPilot's parameter documentation, one per firmware
//! release, for offline use. MCS downloads the one for the release a vehicle runs when it
//! connects; here the user fetches others ahead of time, removes some, and carries them to another
//! PC in a file.

use mcs_ui::bidi::unmarked;
use mcs_ui::tr;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use eframe::egui::{self, Button, ComboBox, Context, Margin, RichText, Stroke, Ui, vec2};
use mcs_map::frame_loop::{TimeFormat, format_time};
use mcs_net::{GroupSetting, NetOverview, NetworkState, ServiceGroup};
use mcs_param_docs::param_meta::{self, DocsCatalog, DocsFile};
use mcs_vehicle::modes::Firmware;
use serde_json::{Value, json};

use super::Cx;
use crate::net_ui::{self, Polled};
use crate::params::docs_folder;
use crate::setup_screen::{Level, note, section, status};
use crate::theme;
use crate::toast::{self, Severity};

const FORMAT: &str = "mcs-param-dictionary";
const EXT: &str = "mcsdict";

fn name(f: Firmware) -> String {
    match f {
        Firmware::ArduPlane => tr!("ArduPilot vehicle type" => "Plane").into(),
        Firmware::ArduCopter => tr!("ArduPilot vehicle types" => "Copter and Heli").into(),
        Firmware::ArduRover => tr!("ArduPilot vehicle types" => "Rover and Boat").into(),
        Firmware::ArduSub => tr!("ArduPilot vehicle type" => "Sub").into(),
        other => format!("{other:?}"),
    }
}

/// "Plane 4.5.7", "Plane latest".
fn full_name(f: Firmware, version: Option<&str>) -> String {
    let vehicle = name(f);
    version.map_or_else(
        || tr!("a firmware's parameter dictionary" => "{vehicle} latest", vehicle),
        |v| format!("{vehicle} {v}"),
    )
}

/// As the app writes it: every dictionary in one JSON document.
fn to_text(files: &[&DocsFile], now: Duration) -> String {
    let at = format_time(TimeFormat::Iso, now.as_secs() as i64);
    json!({ "format": FORMAT, "version": 1, "createdAt": at, "files": files }).to_string()
}

/// The dictionaries in such a file, or in a UI profile's "Parameter dictionary" part.
fn parse(text: &str) -> Result<Vec<DocsFile>, String> {
    let d: Value = serde_json::from_str(text).map_err(|_| tr!("this isn't a parameter dictionary file (not JSON)"))?;
    let list = match d.get("format").and_then(Value::as_str) {
        Some(FORMAT) => d.get("files"),
        Some("mcs-ui-profile") => {
            let part = d.get("parts").and_then(Value::as_array);
            let part = part.and_then(|p| p.iter().find(|p| p.get("id").and_then(Value::as_str) == Some("paramDocs")));
            let part = part.ok_or(tr!("this UI profile has no parameter dictionary (it was exported without one)"))?;
            part.get("paramDocs")
        }
        _ => return Err(tr!("this isn't a parameter dictionary file or a UI profile").into()),
    };
    // One that isn't well formed is left out.
    let files = list.and_then(Value::as_array).into_iter().flatten();
    Ok(files.filter_map(|f| serde_json::from_value(f.clone()).ok()).collect())
}

fn key(f: &DocsFile) -> String {
    format!("{:?}|{}", f.firmware, f.version.as_deref().unwrap_or_default())
}

/// A dictionary to choose. `usable` false: bringing it in would change nothing.
struct Choice {
    index: usize,
    key: String,
    label: String,
    note: String,
    usable: bool,
}

/// What is chosen from, per vehicle type in the table's order: the latest, then the releases,
/// newest first. `here`: this PC's, for an import.
fn choices(files: &[DocsFile], here: Option<&[DocsCatalog]>) -> Vec<(Firmware, Vec<Choice>)> {
    let row = |(index, f): (usize, &DocsFile)| {
        let (mut note, mut usable) = (tr!("downloaded {date}", date = f.date), true);
        if let Some(here) = here {
            let pc = here.iter().find(|c| c.firmware == f.firmware);
            (note, usable) = match (&f.version, pc.and_then(|c| c.latest_date.as_ref())) {
                (None, None) => (tr!("from {date}; not on this PC", date = f.date), true),
                (None, Some(mine)) if f.date > *mine => (tr!("from {date}; newer than this PC's ({mine})", date = f.date, mine), true),
                (None, Some(mine)) => (tr!("from {date}; this PC's is as new ({mine})", date = f.date, mine), false),
                (Some(v), _) if pc.is_some_and(|c| c.releases.iter().any(|r| r.version == *v && r.cached)) => (tr!("already on this PC").into(), false),
                (Some(_), _) => (tr!("not on this PC").into(), true),
            };
        }
        let label = f.version.clone().unwrap_or(tr!("Latest (development)").into());
        Choice {
            index,
            key: key(f),
            label,
            note,
            usable,
        }
    };
    let numbers = |i: usize| -> Vec<u32> {
        let version = files.get(i).and_then(|f| f.version.as_deref()).unwrap_or("4294967295");
        version.split('.').map(|n| n.parse().unwrap_or(0)).collect()
    };
    let of = |fw: Firmware| {
        let mut rows: Vec<Choice> = files.iter().enumerate().filter(|f| f.1.firmware == fw).map(row).collect();
        rows.sort_by_key(|r| std::cmp::Reverse(numbers(r.index)));
        (fw, rows)
    };
    param_meta::DOCUMENTED.into_iter().map(of).filter(|g| !g.1.is_empty()).collect()
}

/// Why nothing can be downloaded now ("Ask first" can: it asks).
fn blocked(o: &NetOverview) -> Option<String> {
    let g = o.groups.iter().find(|g| g.group == ServiceGroup::ArduPilotDownloads)?;
    let off = g.setting.value == GroupSetting::Off;
    if o.status.state == NetworkState::Off {
        Some(tr!("MCS is offline (the network button at the top).").into())
    } else if off && g.setting.locked {
        Some(tr!("{service} is off by your organization's policy.", service = g.label))
    } else if off {
        Some(tr!("{service} is off (above).", service = g.label))
    } else if o.status.state == NetworkState::MirrorsOnly && g.services.iter().all(|s| s.mirror.is_none()) {
        Some(tr!("Mirrors only, and {service} has no mirror (above).", service = g.label))
    } else {
        o.status.no_connection.then(|| tr!("No connection: the network seems down.").into())
    }
}

/// Choosing what goes into the file, or comes in from it.
struct Dialog {
    /// Import: the file's name.
    from: Option<String>,
    files: Vec<DocsFile>,
    chosen: BTreeSet<String>,
}

#[derive(Default)]
struct Shared {
    /// What is being done: `Firmware|version` of a download, or "file".
    busy: Option<String>,
    dialog: Option<Dialog>,
    /// The table is to be read again.
    changed: bool,
}

#[derive(Default)]
pub struct ParamDocs {
    catalog: Polled<Vec<DocsCatalog>>,
    /// `net_ui::changes` it was read after.
    as_of: u64,
    /// The release chosen to add, by vehicle type.
    picked: BTreeMap<String, String>,
    shared: Arc<Mutex<Shared>>,
}

fn look(s: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    s.lock().unwrap_or_else(PoisonError::into_inner)
}

fn file_dialog() -> crate::platform::FileDialog {
    crate::platform::FileDialog::new().add_filter(unmarked(tr!("MCS parameter dictionary")), &[EXT])
}

impl ParamDocs {
    /// Do `work` on a thread of its own, one at a time; what went wrong is said in a toast.
    fn work(&self, ctx: &Context, busy: String, work: impl FnOnce(&Context, &Mutex<Shared>) -> Result<(), String> + Send + 'static) {
        let mut s = look(&self.shared);
        if s.busy.is_some() {
            return;
        }
        s.busy = Some(busy);
        let (shared, ctx2) = (self.shared.clone(), ctx.clone());
        let spawned = crate::platform::spawn("param-dictionaries", move || {
            if let Err(e) = work(&ctx2, &shared) {
                toast::say(&ctx2, Severity::Bad, e);
            }
            let mut s = look(&shared);
            (s.busy, s.changed) = (None, true);
            ctx2.request_repaint();
        });
        if let Err(e) = spawned {
            s.busy = None;
            toast::say(ctx, Severity::Bad, e.to_string());
        }
    }

    fn download(&self, ctx: &Context, fw: Firmware, version: Option<String>) {
        let busy = format!("{fw:?}|{}", version.as_deref().unwrap_or_default());
        self.work(ctx, busy, move |_, _| {
            let v = version.as_deref();
            param_meta::download(fw, v, &docs_folder()).map_err(|e| format!("{}: {e}", full_name(fw, v)))
        });
    }

    fn remove(&self, cx: &Cx<'_>, fw: Firmware, version: Option<String>) {
        let what = full_name(fw, version.as_deref());
        let shared = self.shared.clone();
        cx.params.ask(
            tr!("Parameter dictionaries"),
            tr!("Remove the {what} parameter dictionary from this PC?", what),
            move |p| {
                p.away("param-dictionaries", move |p| {
                    if let Err(e) = param_meta::remove(fw, version.as_deref(), &docs_folder()) {
                        p.problem(tr!("Could not remove {what}: {error}", what, error = e));
                    }
                    look(&shared).changed = true;
                });
            },
        );
    }

    fn start_export(&self, ctx: &Context) {
        self.work(ctx, "file".into(), |ctx, shared| {
            let files = param_meta::export(&docs_folder());
            if files.is_empty() {
                toast::say(ctx, Severity::Info, tr!("There are no dictionaries on this PC to export."));
                return Ok(());
            }
            let chosen = files.iter().map(key).collect();
            look(shared).dialog = Some(Dialog { from: None, files, chosen });
            Ok(())
        });
    }

    fn start_import(&self, ctx: &Context) {
        self.work(ctx, "file".into(), |ctx, shared| {
            let ask = file_dialog().add_filter(unmarked(tr!("MCS UI profile (with a parameter dictionary)")), &["mcsprofile"]);
            let Some(path) = ask.pick_file() else { return Ok(()) };
            let text = std::fs::read_to_string(&path).map_err(|e| tr!("Import failed: {why}", why = format!("{}: {e}", path.display())))?;
            let files = parse(&text).map_err(|e| tr!("Import failed: {why}", why = e))?;
            if files.is_empty() {
                toast::say(ctx, Severity::Warn, tr!("That file has no dictionaries."));
                return Ok(());
            }
            let here = param_meta::catalog(&docs_folder(), false);
            let all = choices(&files, Some(&here));
            let chosen = all.iter().flat_map(|g| &g.1).filter(|c| c.usable).map(|c| c.key.clone()).collect();
            let from = Some(path.file_name().unwrap_or_default().to_string_lossy().into_owned());
            look(shared).dialog = Some(Dialog { from, files, chosen });
            Ok(())
        });
    }

    /// The chosen ones go into a file, or onto this PC.
    fn finish(&self, ctx: &Context, d: Dialog) {
        self.work(ctx, "file".into(), move |ctx, shared| {
            let chosen: Vec<&DocsFile> = d.files.iter().filter(|f| d.chosen.contains(&key(f))).collect();
            let n = chosen.len();
            if d.from.is_some() {
                let files: Vec<DocsFile> = chosen.into_iter().cloned().collect();
                let added = param_meta::import(&docs_folder(), &files).map_err(|e| tr!("Import failed: {why}", why = e))?;
                toast::say(ctx, Severity::Info, tr!("Imported {n} dictionary." | "Imported {n} dictionaries." % added));
                return Ok(());
            }
            let Some(path) = file_dialog().set_file_name(format!("parameter-dictionary.{EXT}")).save_file() else {
                // Back to choosing.
                look(shared).dialog = Some(d);
                return Ok(());
            };
            save(&path, &chosen).map_err(|e| tr!("Export failed: {why}", why = format!("{}: {e}", path.display())))?;
            toast::say(
                ctx,
                Severity::Info,
                tr!(
                    "Exported {n} dictionary to {path}" | "Exported {n} dictionaries to {path}" % n,
                    path = path.display()
                ),
            );
            Ok(())
        });
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx<'_>, net: Option<&NetOverview>) {
        section(ui, tr!("Parameter dictionaries"), |ui| self.contents(ui, cx, net));
        self.dialog(ui.ctx());
    }

    fn contents(&mut self, ui: &mut Ui, cx: &Cx<'_>, net: Option<&NetOverview>) {
        note(
            ui,
            tr!(
                "The descriptions, options and ranges of each parameter, from ArduPilot, one dictionary per firmware release. When a vehicle connects, MCS uses the dictionary for the release it runs, downloading it the first time. For a PC used without internet, download the releases your vehicles run here, then Export… them to a file and Import… it on the other PC (a UI profile exported with \"Parameter dictionary\" ticked carries them too). A removed dictionary is downloaded again when a vehicle running that release connects while online."
            ),
        );
        ui.add_space(8.0);
        if std::mem::take(&mut look(&self.shared).changed) || std::mem::replace(&mut self.as_of, net_ui::changes()) != net_ui::changes() {
            self.catalog.stale();
        }
        let hour = Duration::from_secs(3600);
        let catalog = self.catalog.get(ui.ctx(), hour, || param_meta::catalog(&docs_folder(), true));
        let blocked = net.and_then(blocked);
        let busy = look(&self.shared).busy.clone();
        match &catalog {
            None => {
                ui.weak(tr!("Checking which releases are available…"));
            }
            Some(all) => self.table(ui, cx, all, busy.as_deref(), blocked.as_deref()),
        }
        ui.add_space(10.0);
        ui.add_enabled_ui(busy.is_none(), |ui| {
            ui.horizontal(|ui| {
                let hint = tr!("Save dictionaries from this PC to one file, for another PC: choose which");
                if ui.button(tr!("Export…")).on_hover_text(hint).clicked() {
                    self.start_export(ui.ctx());
                }
                let hint = tr!("Add dictionaries from a file (or a UI profile that has them) that this PC lacks: choose which");
                if ui.button(tr!("Import…")).on_hover_text(hint).clicked() {
                    self.start_import(ui.ctx());
                }
            });
        });
        if let Some(why) = blocked {
            note(ui, &tr!("Downloads off: {blocked} Export… and Import… still work.", blocked = why));
        } else if catalog.is_some_and(|all| all.iter().any(|c| !c.listed)) {
            let text = tr!("ArduPilot's server couldn't be reached: only the dictionaries on this PC are listed.");
            status(ui, Level::Warn, text);
        }
    }

    fn table(&mut self, ui: &mut Ui, cx: &Cx<'_>, all: &[DocsCatalog], busy: Option<&str>, blocked: Option<&str>) {
        let t = theme::of(ui.ctx());
        let free = busy.is_none();
        let small = |s: &str| RichText::new(s).size(11.0).color(t.text_muted);
        // The releases take what the other columns leave.
        let room = (ui.available_width() - 520.0).clamp(120.0, 300.0);
        egui::Grid::new("dictionaries").num_columns(4).spacing(vec2(16.0, 8.0)).show(ui, |ui| {
            for head in [tr!("Vehicle"), tr!("Latest (development)"), tr!("Releases on this PC"), tr!("Add a release")] {
                ui.label(RichText::new(head).font(theme::semibold(12.0)).color(t.text_muted));
            }
            ui.end_row();
            for c in all {
                let id = format!("{:?}", c.firmware);
                ui.label(name(c.firmware));
                ui.horizontal(|ui| {
                    match &c.latest_date {
                        Some(date) => {
                            if chip(ui, date, tr!("Downloaded on this date"), &full_name(c.firmware, None), free) {
                                self.remove(cx, c.firmware, None);
                            }
                        }
                        None => drop(ui.label(small(tr!("not on this PC")))),
                    }
                    let text = if c.latest_date.is_some() { tr!("Update") } else { tr!("Download") };
                    let b = ui.add_enabled(free && c.listed && blocked.is_none(), Button::new(text).min_size(vec2(72.0, 24.0)));
                    let hint = tr!("Download ArduPilot's current (master) parameter dictionary");
                    if b.on_hover_text(hint).on_disabled_hover_text(blocked.unwrap_or(hint)).clicked() {
                        self.download(ui.ctx(), c.firmware, None);
                    }
                });
                ui.allocate_ui(vec2(room, 24.0), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.set_min_width(room);
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        let mut any = false;
                        for r in c.releases.iter().filter(|r| r.cached) {
                            any = true;
                            if chip(ui, &r.version, "", &full_name(c.firmware, Some(&r.version)), free) {
                                self.remove(cx, c.firmware, Some(r.version.clone()));
                            }
                        }
                        if !any {
                            ui.label(small(tr!("no releases" => "none")));
                        }
                    });
                });
                let missing: Vec<&str> = c.releases.iter().filter(|r| !r.cached).map(|r| r.version.as_str()).collect();
                let saved = self.picked.get(&id).map(String::as_str);
                let choice = saved.filter(|s| missing.contains(s)).or(missing.first().copied()).map(str::to_owned);
                ui.horizontal(|ui| {
                    let empty = if c.listed { tr!("all on this PC") } else { tr!("offline") };
                    ui.add_enabled_ui(free && choice.is_some(), |ui| {
                        let list = ComboBox::from_id_salt(&id).width(90.0).selected_text(choice.as_deref().unwrap_or(empty));
                        list.show_ui(ui, |ui| {
                            for v in &missing {
                                if ui.selectable_label(choice.as_deref() == Some(v), *v).clicked() {
                                    self.picked.insert(id.clone(), v.to_string());
                                }
                            }
                        });
                    });
                    let b = ui.add_enabled(free && choice.is_some() && blocked.is_none(), Button::new(tr!("Download")));
                    if b.on_disabled_hover_text(blocked.unwrap_or_default()).clicked() {
                        self.download(ui.ctx(), c.firmware, choice);
                    }
                    let doing = busy.is_some_and(|b| b.starts_with(&format!("{id}|")));
                    ui.add_sized([84.0, 20.0], egui::Label::new(small(if doing { tr!("downloading…") } else { "" })));
                });
                ui.end_row();
            }
        });
    }

    fn dialog(&self, ctx: &Context) {
        let mut s = look(&self.shared);
        if s.busy.is_some() {
            return;
        }
        let Some(d) = &mut s.dialog else { return };
        let here = d.from.is_some().then(|| self.catalog.last()).flatten();
        let groups = choices(&d.files, here.as_deref());
        let usable = || groups.iter().flat_map(|g| &g.1).filter(|c| c.usable);
        let t = theme::of(ctx);
        let r = egui::Modal::new(egui::Id::unique("param dictionaries")).show(ctx, |ui| {
            ui.set_width(460.0);
            let title = match &d.from {
                Some(f) => tr!("Import parameter dictionaries from {source}", source = f),
                None => tr!("Export parameter dictionaries").into(),
            };
            ui.label(RichText::new(title).font(theme::bold(t.font_size + 1.0)));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.weak(if d.from.is_some() {
                    tr!("Add these to this PC:")
                } else {
                    tr!("Put these in the file:")
                });
                if ui.button(tr!("select all" => "All")).clicked() {
                    d.chosen.extend(usable().map(|c| c.key.clone()));
                }
                if ui.button(tr!("select none" => "None")).clicked() {
                    d.chosen.clear();
                }
            });
            ui.add_space(6.0);
            let most = (ctx.content_rect().height() - 260.0).max(120.0);
            egui::ScrollArea::vertical().max_height(most).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (fw, rows) in &groups {
                    let keys: Vec<&String> = rows.iter().filter(|c| c.usable).map(|c| &c.key).collect();
                    let on = keys.iter().filter(|k| d.chosen.contains(**k)).count();
                    let mut all = !keys.is_empty() && on == keys.len();
                    let text = RichText::new(name(*fw)).font(theme::semibold(t.font_size));
                    let b = egui::Checkbox::new(&mut all, text).indeterminate(on > 0 && on < keys.len());
                    if ui.add_enabled(!keys.is_empty(), b).changed() {
                        for k in keys {
                            if all {
                                d.chosen.insert(k.clone());
                            } else {
                                d.chosen.remove(k);
                            }
                        }
                    }
                    for c in rows {
                        ui.horizontal(|ui| {
                            ui.add_space(20.0);
                            let mut on = c.usable && d.chosen.contains(&c.key);
                            let b = egui::Checkbox::new(&mut on, &c.label);
                            ui.add_enabled_ui(c.usable, |ui| {
                                let r = ui.add_sized([170.0, 22.0], |ui: &mut Ui| {
                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(b)).inner
                                });
                                if r.changed() && !d.chosen.remove(&c.key) {
                                    d.chosen.insert(c.key.clone());
                                }
                            });
                            ui.label(RichText::new(&c.note).size(11.0).color(t.text_muted));
                        });
                    }
                }
            });
            if d.from.is_some() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr!("Nothing on this PC is removed or replaced by an older copy."))
                        .size(11.0)
                        .color(t.text_muted),
                );
            }
            ui.add_space(10.0);
            let count = usable().filter(|c| d.chosen.contains(&c.key)).count();
            ui.horizontal(|ui| {
                ui.weak(tr!("{selRows} selected", selRows = count));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = if d.from.is_some() { tr!("Import") } else { tr!("Export…") };
                    let go = theme::colored(text, t.accent_dim, t.accent).min_size(vec2(80.0, 26.0));
                    let go = ui.add_enabled(count > 0, go).clicked();
                    (go, ui.button(tr!("Cancel")).clicked())
                })
                .inner
            })
            .inner
        });
        let (go, cancel) = r.inner;
        if go || cancel || r.should_close() {
            let d = s.dialog.take();
            drop(s);
            if let Some(d) = d.filter(|_| go) {
                self.finish(ctx, d);
            }
        }
    }
}

fn save(path: &Path, files: &[&DocsFile]) -> Result<(), String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    mcs_util::file::write_whole(path, to_text(files, now).as_bytes()).map_err(|e| e.to_string())
}

/// A dictionary on this PC, with a ✕. True: remove it.
fn chip(ui: &mut Ui, text: &str, hint: &str, what: &str, enabled: bool) -> bool {
    let t = theme::of(ui.ctx());
    let frame = egui::Frame::new().stroke(Stroke::new(1.0, t.border)).corner_radius(3.0);
    let margin = Margin {
        left: 6,
        right: 2,
        top: 1,
        bottom: 1,
    };
    let r = frame.inner_margin(margin).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().interact_size.y = 16.0;
            let r = ui.label(RichText::new(text).size(11.0));
            if !hint.is_empty() {
                r.on_hover_text(hint);
            }
            let x = Button::new(RichText::new("✕").size(11.0).color(t.text_muted)).frame(false);
            let x = ui.add_enabled(enabled, x);
            x.on_hover_text(tr!("Remove the {what} parameter dictionary from this PC", what)).clicked()
        })
        .inner
    });
    r.inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_param_docs::param_meta::DocsRelease;

    fn file(fw: Firmware, version: Option<&str>, date: &str) -> DocsFile {
        DocsFile {
            firmware: fw,
            version: version.map(Into::into),
            date: date.into(),
            data: "H4sI".into(),
        }
    }

    #[test]
    fn a_file_comes_back_as_it_was_written() {
        let f = file(Firmware::ArduPlane, Some("4.5.7"), "2026-12-01");
        let text = to_text(&[&f], Duration::from_secs(0));
        assert!(text.contains(r#""createdAt":"1970-01-01T00:00:00Z""#), "{text}");
        let back = parse(&text).unwrap();
        assert_eq!((back.len(), key(&back[0]).as_str()), (1, "ArduPlane|4.5.7"));
        assert!(parse("{}").is_err() && parse("x").is_err());
    }

    #[test]
    fn a_profile_carries_them_too() {
        let with = r#"{"format":"mcs-ui-profile","parts":[{"id":"paramDocs","paramDocs":[
            {"firmware":"ArduSub","version":null,"date":"2026-12-01","data":"x"}, {"firmware":"ArduSub"}, 3]}]}"#;
        assert_eq!(parse(with).unwrap().len(), 1, "malformed ones are left out");
        assert!(parse(r#"{"format":"mcs-ui-profile","parts":[]}"#).unwrap_err().contains("without one"));
    }

    #[test]
    fn an_import_offers_what_this_pc_lacks() {
        let here = [DocsCatalog {
            firmware: Firmware::ArduPlane,
            latest_date: Some("2026-12-10".into()),
            releases: vec![DocsRelease {
                version: "4.9.1".into(),
                cached: true,
            }],
            listed: true,
        }];
        let plane = |v, d| file(Firmware::ArduPlane, v, d);
        let files = [
            plane(Some("4.9.1"), "2026-12-01"),
            file(Firmware::ArduSub, None, "2026-12-01"),
            plane(Some("4.10.0"), "2026-12-01"),
            plane(None, "2026-12-01"),
        ];
        let got = choices(&files, Some(&here));
        let rows: Vec<_> = got[0].1.iter().map(|c| (c.label.as_str(), c.usable)).collect();
        assert_eq!(rows, [("Latest (development)", false), ("4.10.0", true), ("4.9.1", false)]);
        assert_eq!((got[1].0, got[1].1[0].usable), (Firmware::ArduSub, true));
    }
}
