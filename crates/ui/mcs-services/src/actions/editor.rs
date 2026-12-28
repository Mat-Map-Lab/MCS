//! SETTINGS > Actions tab (src/layout/ActionsLayoutEditor.tsx): the only place where the tab's
//! grids are arranged. Tiles are dragged in from the button bank, moved, sized by their corner,
//! and dragged back onto the bank to remove them.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::sync::Arc;

use egui::{self, Align, Align2, Color32, FontId, Id, Key, LayerId, Layout, Order, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2};
use mcs_logic::model::{ControlType, LogicControl};
use mcs_vehicle::modes::{self, Firmware};
use mcs_vehicle::vehicle::{VehicleClass, VehicleState};

use super::Commands;
use super::grid::{Cells, Grid, GridTile, HIDE_USED, Info, Kind, MAIN, MAX_COLS, MAX_PRESETS, MAX_ROWS, MAX_TEXT, PRESET_VEHICLES, Settings, new_key};
use super::tiles::{self, GAP, QUICK_SLOTS, ROW, TILE_DEFS, Tiles, View, control_of, def_of, quick_modes, tile_name};
use crate::confirm_editor::{frame, intro, table};
use crate::joystick::Handle;
use crate::logic;
use mcs_ui::button_color;
use mcs_ui::confirm::Risky;
use mcs_ui::confirm_styles::Place;
use mcs_ui::theme::{self, Theme};
use mcs_ui::toast;

const STAGE_WIDTH: f32 = 620.0;
const PAD: f32 = 6.0;
const BANK_WIDTH: f32 = 210.0;
const TAKEN: Msg = msg!("Those cells are taken: a tile can only go on free cells.");

/// A button of the bank: a tile type, one quick mode, or one button or switch of the user's.
#[derive(Clone)]
struct Item {
    kind: Kind,
    mode: Option<usize>,
    control: Option<String>,
    label: String,
    hint: String,
    group: Msg,
    w: usize,
    h: usize,
}

/// Every button the grid can hold, with the user's own.
fn bank(controls: &[LogicControl]) -> Vec<Item> {
    let of = |d: &tiles::TileDef, label: String, hint: String| Item {
        kind: d.kind,
        mode: None,
        control: None,
        label,
        hint,
        group: d.group,
        w: d.w,
        h: d.h,
    };
    let items = TILE_DEFS.iter().filter(|d| tiles::is_here(d.kind)).flat_map(|d| match d.kind {
        Kind::Mode => (0..QUICK_SLOTS)
            .map(|i| {
                let n = i + 1;
                let hint = tr!("The vehicle type's quick mode {n} (pick a fixed mode instead in the tile's options)", n);
                Item {
                    mode: Some(i),
                    ..of(d, tr!("Quick mode {n}", n), hint)
                }
            })
            .collect(),
        Kind::Control => controls
            .iter()
            .map(|c| {
                let hint = match c.kind {
                    ControlType::Button => tr!("Your button (SETTINGS > Buttons & Switches)"),
                    ControlType::Switch => tr!("Your switch (SETTINGS > Buttons & Switches)"),
                };
                let name = if c.name.is_empty() { tr!("(unnamed)") } else { &c.name };
                Item {
                    control: Some(c.id.clone()),
                    ..of(d, name.into(), hint.into())
                }
            })
            .collect(),
        _ => vec![of(d, d.label.tr().into(), d.hint.tr().into())],
    });
    items.collect()
}

impl Item {
    /// The tile that is this button; a heading is never used up.
    fn on<'a>(&self, g: &'a Grid) -> Option<&'a GridTile> {
        let same = |t: &&GridTile| {
            t.kind == self.kind && self.kind != Kind::Heading && {
                (self.mode.is_none() || t.quick() == self.mode) && (self.control.is_none() || t.control == self.control)
            }
        };
        g.tiles.iter().find(same)
    }

    fn tile(&self, at: Cells) -> GridTile {
        GridTile {
            mode: self.mode.map(|n| format!("quick:{n}")),
            control: self.control.clone(),
            text: (self.kind == Kind::Heading).then(|| "Heading".into()),
            ..GridTile::new(new_key(), self.kind, at)
        }
    }
}

/// A tile being moved, or sized by its corner.
#[derive(Clone)]
struct Drag {
    key: String,
    size: bool,
    from: Pos2,
    target: Cells,
    to_bank: bool,
}

/// What was done in the bank this frame.
enum Asked {
    Show(String),
    Add(Item),
    Held(Item, Pos2),
    Dropped(Item, Pos2),
}

#[derive(Default)]
pub struct Editor {
    /// The preset being edited; None: the one the tab shows.
    chosen: Option<String>,
    selected: Option<String>,
    drag: Option<Drag>,
    /// The preset's name while it is typed: an empty one isn't kept.
    draft: Option<String>,
    tiles: Tiles,
    controls: Arc<Vec<LogicControl>>,
}

fn small(text: impl Into<String>) -> RichText {
    RichText::new(text).small()
}

fn type_names(ids: &[VehicleClass]) -> String {
    if ids.is_empty() {
        return tr!("no vehicle type").into();
    }
    let names = PRESET_VEHICLES.iter().filter(|v| ids.contains(&v.0)).map(|v| v.1.tr());
    names.collect::<Vec<_>>().join(", ")
}

fn cells_text(t: &GridTile) -> String {
    let (w, h, column, row) = (t.w, t.h, t.x + 1, t.y + 1);
    if w * h == 1 {
        tr!("{w} × {h} cell, column {column}, row {row}", w, h, column, row)
    } else {
        tr!("{w} × {h} cells, column {column}, row {row}", w, h, column, row)
    }
}

impl Editor {
    pub fn ui(&mut self, ui: &mut Ui, v: Option<&VehicleState>, commands: &Commands, joystick: Option<&Handle>) {
        let mut kept = Settings::load();
        let before = kept.clone();
        self.page(ui, &mut kept, v, commands, joystick);
        if kept != before {
            kept.save();
        }
    }

    fn page(&mut self, ui: &mut Ui, kept: &mut Settings, v: Option<&VehicleState>, commands: &Commands, joystick: Option<&Handle>) {
        let link = logic::of(ui.ctx());
        self.controls = link.as_ref().map(logic::Link::controls).unwrap_or_default();
        frame(ui, "actions tab", |ui| {
            let live = v.map(|v| kept.preset_for(v.vehicle_class).to_string());
            let chosen = self.chosen.get_or_insert_with(|| live.clone().unwrap_or_else(|| MAIN.into())).clone();
            let id = if kept.presets().iter().any(|p| p.id == chosen) { chosen } else { MAIN.into() };
            self.head(ui, kept, &id);
            self.presets(ui, kept, &id, live.as_deref());
            // Another one may have been chosen, or this one deleted: shown from the next frame on.
            if self.chosen.as_ref() == Some(&id) || self.chosen.is_none() {
                self.size(ui, kept, &id);
                let on_tab = v.filter(|_| live.as_deref() == Some(&id));
                let sample;
                let v = match on_tab {
                    Some(v) => v,
                    None => {
                        sample = tiles::sample(kept.vehicles_of(&id).first().copied().unwrap_or(VehicleClass::Plane));
                        &sample
                    }
                };
                let view = View {
                    v,
                    items: &[],
                    commands,
                    params: None,
                    joystick,
                    link: 0,
                    live: false,
                };
                self.arrange(ui, kept, &id, &view);
            } else {
                ui.ctx().request_repaint();
            }
            ui.add_space(22.0);
            ui.label(RichText::new(tr!("Confirmations")).font(theme::bold(14.0)));
            intro(
                ui,
                tr!("How the tab's risky buttons ask before acting. Every button in MCS that asks is on SETTINGS › Confirmations."),
            );
            table(ui, Some(Place::Actions), |c| kept.has_control(&c.id));
        });
    }

    fn head(&mut self, ui: &mut Ui, kept: &mut Settings, id: &str) {
        let (standard, now) = (Grid::default(), kept.grid(id));
        let changed = (now.cols, now.rows, &now.tiles) != (standard.cols, standard.rows, &standard.tiles);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(changed && !kept.locked(), |ui| {
                let b = Risky::new("defaultGrid", id, tr!("Default grid")).question(tr!("Replace with the default?"));
                if b.ui(ui, tr!("Replace this preset's grid with the built-in one")) {
                    let g = kept.grid_mut(id);
                    *g = Grid { locked: g.locked, ..standard };
                    self.selected = None;
                }
            });
        });
        let main = kept.name(MAIN).replace('*', "");
        intro(
            ui,
            &tr!(
                "The Actions tab is a grid of tiles, arranged only here. Each preset is a grid of its own, used automatically for the vehicle types ticked on it; {mainName} is used for every other type. Changes go straight into the preset shown. Drag a button from the bank onto a free cell to add it, drag a tile to move it and drag its corner to make it span more cells; it can only go on free cells. Drag a tile back onto the bank to remove it. On the tab the grid always fits the panel: the tiles and their text get smaller with it, so there is never a scroll bar.",
                mainName = main
            ),
        );
    }

    /// The preset shown and changed, its name, new and delete, and the vehicle types it is for.
    fn presets(&mut self, ui: &mut Ui, kept: &mut Settings, id: &str, live: Option<&str>) {
        let (t, locked) = (theme::of(ui.ctx()), kept.locked());
        let main = kept.name(MAIN).to_string();
        let mut choose = None;
        let boxed = egui::Frame::new().fill(t.bg_panel).stroke(Stroke::new(1.0, t.border)).corner_radius(4.0);
        boxed.inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(tr!("an Actions tab preset" => "Preset"));
                let shown = |id: &str| format!("{} · {}", kept.name(id), type_names(&kept.vehicles_of(id)));
                let r = ui.allocate_ui_with_layout(vec2(260.0, 24.0), Layout::left_to_right(Align::Center), |ui| {
                    let list = egui::ComboBox::from_id_salt("preset").selected_text(shown(id)).width(260.0).truncate();
                    list.show_ui(ui, |ui| {
                        for p in std::iter::once(MAIN).chain(kept.presets().iter().map(|p| p.id.as_str())) {
                            if ui.selectable_label(p == id, shown(p)).clicked() {
                                choose = Some(p.to_string());
                            }
                        }
                    })
                });
                r.inner.response.on_hover_text(tr!("The preset shown below (and changed)"));

                let mut name = self.draft.clone().unwrap_or_else(|| kept.name(id).into());
                let edit = egui::TextEdit::singleline(&mut name).char_limit(40).desired_width(150.0);
                let r = ui.add_enabled(!locked, edit).on_hover_text(tr!("The preset's name"));
                if r.changed() {
                    if !name.trim().is_empty() {
                        kept.rename(id, &name);
                    }
                    self.draft = Some(name);
                }
                if r.lost_focus() {
                    self.draft = None;
                }

                let full = kept.presets().len() >= MAX_PRESETS;
                let hint = if full {
                    tr!("There can be {most} presets at most", most = MAX_PRESETS + 1)
                } else {
                    tr!("A new preset, starting as a copy of this one").into()
                };
                let new = ui.add_enabled(!locked && !full, egui::Button::new(tr!("+ New preset")));
                if new.on_hover_text(&hint).on_disabled_hover_text(&hint).clicked() {
                    choose = kept.add_preset(id);
                }
                let hint = if id == MAIN {
                    tr!(
                        "{mainName} can't be deleted: it is used for every vehicle type no other preset has",
                        mainName = main
                    )
                } else {
                    tr!("Delete {name}; its vehicle types go back to {mainName}", name = kept.name(id), mainName = main)
                };
                let deleted = ui.add_enabled_ui(!locked && id != MAIN, |ui| {
                    Risky::new("delete", ("preset", id), tr!("Delete preset"))
                        .question(tr!("Delete it?"))
                        .ui(ui, &hint)
                });
                if deleted.inner {
                    kept.delete_preset(id);
                    choose = Some(MAIN.into());
                }
                if live == Some(id) {
                    ui.label(RichText::new(tr!("● On the Actions tab now")).size(12.0).color(t.accent));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.weak(tr!("Used for"));
                if id == MAIN {
                    ui.label(type_names(&kept.vehicles_of(MAIN)));
                    ui.label(small(tr!("(every vehicle type not ticked on another preset)")).weak());
                    return;
                }
                for (class, label) in PRESET_VEHICLES {
                    let label = label.tr();
                    let owner = kept.preset_for(class).to_string();
                    let owned_by = kept.name(&owner).to_string();
                    let (mut on, elsewhere) = (owner == id, owner != id && owner != MAIN);
                    let hint = if on {
                        tr!("Untick: {label} goes back to {mainName}", label, mainName = main)
                    } else if elsewhere {
                        tr!("Now on {ownerName}: ticking moves it here", ownerName = owned_by)
                    } else {
                        tr!("Now on {mainName}", mainName = main)
                    };
                    let text = if elsewhere { format!("{label} ({owned_by})") } else { label.into() };
                    if ui.add_enabled(!locked, egui::Checkbox::new(&mut on, text)).on_hover_text(hint).changed() {
                        kept.set_vehicle(id, class, on);
                    }
                }
            });
        });
        if let Some(id) = choose {
            (self.chosen, self.selected, self.draft, self.drag) = (Some(id), None, None, None);
        }
    }

    /// Columns, rows and the lock.
    fn size(&mut self, ui: &mut Ui, kept: &mut Settings, id: &str) {
        let t = theme::of(ui.ctx());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let mut locked = kept.locked();
            let g = kept.grid_mut(id);
            let (mut cols, mut rows) = (g.cols, g.rows);
            ui.add_enabled_ui(!locked, |ui| {
                for (name, n, most) in [(tr!("Columns"), &mut cols, MAX_COLS), (tr!("Rows"), &mut rows, MAX_ROWS)] {
                    ui.label(name);
                    let list = egui::ComboBox::from_id_salt(name).selected_text(n.to_string()).width(56.0);
                    list.height(400.0).show_ui(ui, |ui| {
                        for i in 1..=most {
                            ui.selectable_value(n, i, i.to_string());
                        }
                    });
                    ui.add_space(8.0);
                }
            });
            if (cols, rows) != (g.cols, g.rows) {
                match g.tiles.iter().find(|t| t.x + t.w > cols || t.y + t.h > rows) {
                    Some(t) => say(
                        ui,
                        tr!("\"{name}\" is in the way: move or remove it first.", name = tile_name(t, &self.controls)),
                    ),
                    None => (g.cols, g.rows) = (cols, rows),
                }
            }
            let text = if locked {
                RichText::new(tr!("🔒 Grid locked")).font(theme::bold(t.font_size)).color(t.warn)
            } else {
                RichText::new(tr!("Lock grid"))
            };
            let hint = tr!("Freeze every preset: no moving, resizing, adding or removing tiles, and no preset changes, until unlocked");
            if ui.checkbox(&mut locked, text).on_hover_text(hint).changed() {
                kept.lock(locked);
                (self.selected, self.drag) = (None, None);
            }
        });
        ui.add_space(6.0);
    }

    /// The bank, the grid beside it, and the chosen tile's options under that.
    fn arrange(&mut self, ui: &mut Ui, kept: &mut Settings, id: &str, view: &View) {
        let locked = kept.locked();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            let mut asked = None;
            let bank = ui.allocate_ui_with_layout(vec2(BANK_WIDTH, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                asked = self.bank(ui, kept, id, view.v.firmware);
            });
            let bank = bank.response.rect;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                self.stage(ui, kept.grid_mut(id), view, locked, bank, asked);
                ui.add_space(12.0);
                self.options(ui, kept.grid_mut(id), locked);
            });
        });
    }

    fn bank(&mut self, ui: &mut Ui, kept: &Settings, id: &str, fw: Firmware) -> Option<Asked> {
        let t = theme::of(ui.ctx());
        let locked = kept.locked();
        let dropping = self.drag.as_ref().is_some_and(|d| d.to_bank);
        let mut asked = None;
        let mut hide_used = HIDE_USED.get();
        ui.set_width(BANK_WIDTH);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("Button bank")).font(theme::bold(t.font_size)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = ui.checkbox(&mut hide_used, RichText::new(tr!("Hide used")).size(12.0));
                if r.on_hover_text(tr!("Leave out the buttons already on the grid")).changed() {
                    HIDE_USED.set(&hide_used);
                }
            });
        });
        let g = kept.grid(id);
        let items: Vec<Item> = bank(&self.controls).into_iter().filter(|i| !(hide_used && i.on(g).is_some())).collect();
        let (fill, border) = if dropping {
            (t.bg_panel.lerp_to_gamma(t.danger, 0.1), t.danger)
        } else {
            (t.bg_panel, t.border)
        };
        let boxed = egui::Frame::new()
            .fill(fill)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(4.0)
            .inner_margin(6.0);
        let list = boxed.show(ui, |ui| {
            ui.set_width(BANK_WIDTH - 14.0);
            ui.spacing_mut().item_spacing.y = 3.0;
            // Dragged buttons, not the list, follow the pointer.
            let scroll = ScrollArea::vertical()
                .id_salt("bank")
                .max_height(560.0)
                .min_scrolled_height(560.0)
                .auto_shrink([false, true]);
            scroll.show(ui, |ui| {
                let mut group = None;
                for item in &items {
                    if group != Some(item.group) {
                        if group.is_some() {
                            ui.add_space(5.0);
                        }
                        group = Some(item.group);
                        ui.label(RichText::new(item.group.tr().to_uppercase()).font(theme::semibold(11.0)).color(t.text_muted));
                    }
                    asked = bank_item(ui, t, item, g, fw, locked).or(asked.take());
                }
                if items.iter().all(|i| i.kind == Kind::Heading) {
                    ui.label(small(tr!("Every button is on the grid.")).weak());
                }
            });
        });
        if dropping {
            let text = tr!("Drop to remove it from the grid");
            let at = list.response.rect.center();
            let p = ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::unique("bank drop")));
            tag(&p, at, Align2::CENTER_CENTER, text, theme::semibold(12.0), t.danger, t.bg_panel, Some(t.danger));
        }
        asked
    }

    fn place(&mut self, g: &mut Grid, item: &Item, at: Cells) {
        let tile = item.tile(at);
        self.selected = Some(tile.key.clone());
        g.tiles.push(tile);
    }

    /// The picture of the tab, with a layer over it to choose, move and size its tiles.
    fn stage(&mut self, ui: &mut Ui, g: &mut Grid, view: &View, locked: bool, bank: Rect, asked: Option<Asked>) {
        let t = theme::of(ui.ctx());
        let height = 2.0 * PAD + g.rows as f32 * ROW + GAP * (g.rows as f32 - 1.0);
        let (stage, back) = ui.allocate_exact_size(vec2(STAGE_WIDTH, height), Sense::click());
        let area = stage.shrink(PAD);
        ui.painter().rect(stage, 4.0, t.bg_panel, Stroke::new(1.0, t.border), StrokeKind::Inside);
        let guide = Stroke::new(1.0, t.text_muted.gamma_multiply(0.35));
        for (x, y) in (0..g.rows).flat_map(|y| (0..g.cols).map(move |x| (x, y))) {
            // Only where they show: not under a tile.
            let one = Cells { x, y, w: 1, h: 1 };
            if g.fits(one, "") {
                dashed(ui.painter(), tiles::place(area, g, ROW, one), guide);
            }
        }
        self.tiles.ui(ui, area, g, view, &mut 3);
        if back.clicked() {
            self.selected = None;
        }

        let pointer = ui.input(|i| i.pointer.latest_pos());
        let mut ended = false;
        for tile in &g.tiles {
            let r = tiles::place(area, g, ROW, tile.cells());
            let name = tile_name(tile, &self.controls);
            let id = ui.scope_id().with(("tile", &tile.key));
            let hint = if locked {
                tr!("{name} (grid locked)", name)
            } else {
                tr!("{name}: drag to move, or onto the button bank to remove", name)
            };
            let whole = ui.interact(r, id, if locked { Sense::click() } else { Sense::click_and_drag() });
            let corner = Rect::from_min_size(r.max - vec2(10.0, 10.0), vec2(12.0, 12.0));
            let sizer = (!locked).then(|| ui.interact(corner, id.with("size"), Sense::click_and_drag()));
            let pressed = |r: &egui::Response| r.is_pointer_button_down_on() || r.clicked();
            if pressed(&whole) || sizer.as_ref().is_some_and(pressed) {
                self.selected = Some(tile.key.clone());
            }
            for (r, size) in [(Some(&whole), false), (sizer.as_ref(), true)] {
                let Some(r) = r else { continue };
                if r.drag_started_by(egui::PointerButton::Primary) {
                    self.drag = Some(Drag {
                        key: tile.key.clone(),
                        size,
                        from: ui.input(|i| i.pointer.press_origin()).unwrap_or(corner.center()),
                        target: tile.cells(),
                        to_bank: false,
                    });
                }
                ended |= r.drag_stopped();
            }

            let hovered = whole.hovered() || sizer.as_ref().is_some_and(|s| s.hovered());
            let selected = self.selected.as_ref() == Some(&tile.key);
            let p = ui.painter();
            if self.drag.as_ref().is_some_and(|d| d.key == tile.key) {
                p.rect_filled(r, 3.0, t.bg_panel.gamma_multiply(0.55));
            }
            if selected {
                p.rect_stroke(r, 3.0, Stroke::new(2.0, t.accent), StrokeKind::Inside);
            } else if hovered {
                p.rect_filled(r, 3.0, t.text.gamma_multiply(0.06));
                dashed(p, r, Stroke::new(1.0, t.text_muted));
            }
            if let Some(s) = sizer {
                if selected || hovered {
                    p.rect_filled(corner, 2.0, t.accent);
                }
                s.on_hover_cursor(egui::CursorIcon::ResizeNwSe).on_hover_text(tr!("Drag to change the size"));
                whole.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text(hint);
            } else {
                whole.on_hover_text(hint);
            }
        }
        // Over the other tiles.
        if let Some(tile) = self.selected.as_ref().and_then(|k| g.find(k)) {
            let r = tiles::place(area, g, ROW, tile.cells());
            let at = r.left_top() - vec2(2.0, 1.0);
            tag(
                ui.painter(),
                at,
                Align2::LEFT_BOTTOM,
                &tile_name(tile, &self.controls),
                FontId::proportional(11.0),
                Color32::BLACK,
                t.accent,
                None,
            );
        }
        if let Some(p) = pointer {
            self.dragged(ui, g, area, bank, p);
        }
        if ended {
            self.drop_tile(ui, g);
        } else if !ui.input(|i| i.pointer.any_down()) {
            // The window lost it: nothing moves.
            self.drag = None;
        }
        self.take_from_bank(ui, g, stage, area, asked);
    }

    /// Where the tile being dragged would go now.
    fn dragged(&mut self, ui: &Ui, g: &Grid, area: Rect, bank: Rect, p: Pos2) {
        let Some(d) = &mut self.drag else { return };
        let Some(tile) = g.find(&d.key) else {
            self.drag = None;
            return;
        };
        let steps = |by: f32, step: f32| (by / step).round() as isize;
        let (dx, dy) = (steps(p.x - d.from.x, tiles::column(area, g) + GAP), steps(p.y - d.from.y, ROW + GAP));
        let moved = |n: usize, by: isize, least: usize, most: usize| n.saturating_add_signed(by).clamp(least, most.max(least));
        d.target = if d.size {
            Cells {
                w: moved(tile.w, dx, 1, g.cols - tile.x),
                h: moved(tile.h, dy, 1, g.rows - tile.y),
                ..tile.cells()
            }
        } else {
            Cells {
                x: moved(tile.x, dx, 0, g.cols - tile.w),
                y: moved(tile.y, dy, 0, g.rows - tile.h),
                ..tile.cells()
            }
        };
        d.to_bank = !d.size && bank.contains(p);
        if !d.to_bank {
            ghost(ui, tiles::place(area, g, ROW, d.target), g.fits(d.target, &d.key));
        }
    }

    fn drop_tile(&mut self, ui: &Ui, g: &mut Grid) {
        let Some(d) = self.drag.take() else { return };
        if d.to_bank {
            g.tiles.retain(|t| t.key != d.key);
            self.selected = None;
        } else if g.fits(d.target, &d.key) {
            if let Some(t) = g.tiles.iter_mut().find(|t| t.key == d.key) {
                t.put_at(d.target);
            }
        } else {
            say(ui, TAKEN.tr());
        }
    }

    /// A button of the bank, pressed or dragged.
    fn take_from_bank(&mut self, ui: &Ui, g: &mut Grid, stage: Rect, area: Rect, asked: Option<Asked>) {
        let t = theme::of(ui.ctx());
        let target = |g: &Grid, item: &Item, p: Pos2| {
            stage.contains(p).then(|| {
                let (x, y) = tiles::cell_at(area, g, p);
                g.drop_spot(item.w, item.h, x, y)
            })
        };
        match asked {
            None => {}
            Some(Asked::Show(key)) => self.selected = Some(key),
            // At its usual size in the first free place, else in one cell.
            Some(Asked::Add(item)) => {
                let usual = g.free_spot(item.w.min(g.cols), item.h.min(g.rows));
                match usual.or_else(|| g.free_spot(1, 1)) {
                    Some(at) => self.place(g, &item, at),
                    None => say(ui, tr!("No free cell: add a row or a column, or remove a tile.")),
                }
            }
            Some(Asked::Held(item, p)) => {
                let to = target(g, &item, p);
                if let Some((at, ok)) = to {
                    ghost(ui, tiles::place(area, g, ROW, at), ok);
                }
                let (color, fill) = if to.is_some_and(|t| !t.1) {
                    (Color32::WHITE, t.danger)
                } else {
                    (Color32::BLACK, t.accent)
                };
                let over = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("bank ghost")));
                let at = p + vec2(12.0, 12.0);
                tag(&over, at, Align2::LEFT_TOP, &item.label, FontId::proportional(12.0), color, fill, None);
            }
            Some(Asked::Dropped(item, p)) => match target(g, &item, p) {
                Some((at, true)) => self.place(g, &item, at),
                Some(_) => say(ui, TAKEN.tr()),
                None => {}
            },
        }
    }

    /// The chosen tile's options.
    fn options(&mut self, ui: &mut Ui, g: &mut Grid, locked: bool) {
        let t = theme::of(ui.ctx());
        let Some(tile) = self.selected.as_ref().and_then(|k| g.tiles.iter_mut().find(|t| t.key == *k)) else {
            let first = if locked {
                tr!("The grid is locked. Untick Lock grid to change it.")
            } else {
                tr!(
                    "Click a tile to choose its options or remove it. Drag a button from the bank to add it (or double-click it: it goes in the first free place)."
                )
            };
            let modes = tr!(
                "Quick mode buttons show the vehicle type's usual modes (Plane: Auto, Loiter, RTL…; Copter: Auto, Loiter, RTL, AltHold…). A cell stays empty when the vehicle has no such mode. For a button that is always one mode, add a quick mode button and pick the mode in its options."
            );
            ui.set_max_width(STAGE_WIDTH);
            ui.label(small(first).weak());
            ui.add_space(8.0);
            ui.label(small(modes).weak());
            return;
        };
        let def = def_of(tile.kind);
        let controls = self.controls.clone();
        let mut remove = false;
        ui.push_id(tile.key.clone(), |ui| {
            ui.set_max_width(250.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(RichText::new(tile_name(tile, &controls)).font(theme::bold(t.font_size)));
            ui.label(small(def.hint.tr()).weak());
            ui.add_enabled_ui(!locked, |ui| {
                match tile.kind {
                    Kind::Mode => mode_list(ui, tile),
                    Kind::Heading => {
                        ui.horizontal(|ui| {
                            ui.label(tr!("a heading's text" => "Text"));
                            let mut text = tile.text.clone().unwrap_or_default();
                            let edit = egui::TextEdit::singleline(&mut text).char_limit(MAX_TEXT).desired_width(200.0);
                            if ui.add(edit).changed() {
                                tile.text = Some(text);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(tr!("Also show"));
                            let choices = [
                                (None, tr!("a heading shows nothing more" => "Nothing")),
                                (Some(Info::Mode), tr!("The current flight mode")),
                                (Some(Info::Mission), tr!("The current mission item")),
                            ];
                            let shown = choices.iter().find(|c| c.0 == tile.info).map_or("", |c| c.1);
                            egui::ComboBox::from_id_salt("info").selected_text(shown).width(170.0).show_ui(ui, |ui| {
                                for (info, name) in choices {
                                    ui.selectable_value(&mut tile.info, info, name);
                                }
                            });
                        });
                    }
                    _ => {}
                }
                if def.color {
                    button_color::field(ui, t, &mut tile.color, tiles::default_color(tile.kind));
                }
                // Its own color, the same wherever it is pressed.
                if let Some(control) = control_of(tile, &controls) {
                    let mut color = control.color.clone();
                    button_color::field(ui, t, &mut color, None);
                    if color != control.color
                        && let Some(link) = logic::of(ui.ctx())
                    {
                        let mut all = controls.to_vec();
                        all.iter_mut().filter(|c| c.id == control.id).for_each(|c| c.color = color.clone());
                        link.set_controls(all);
                    }
                }
            });
            if matches!(tile.kind, Kind::Arm | Kind::Safety) {
                ui.label(small(tr!("Its color shows the vehicle's state, so it can't be changed.")).weak());
            }
            ui.label(small(cells_text(tile)).weak());
            ui.add_enabled_ui(!locked, |ui| {
                remove = Risky::new("delete", ("tile", tile.key.clone()), tr!("Remove tile"))
                    .question(tr!("Remove it?"))
                    .ui(ui, "");
            });
        });
        if remove {
            let key = self.selected.take();
            g.tiles.retain(|t| Some(&t.key) != key.as_ref());
        }
    }
}

fn say(ui: &Ui, text: impl Into<String>) {
    toast::warn(ui.ctx(), text);
}

fn bank_item(ui: &mut Ui, t: Theme, item: &Item, g: &Grid, fw: Firmware, locked: bool) -> Option<Asked> {
    let used = item.on(g);
    let sense = if locked { Sense::click() } else { Sense::click_and_drag() };
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), sense);
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    if response.hovered() || response.has_focus() {
        p.rect_filled(r, 3.0, t.text.gamma_multiply(0.06));
    }
    let border = if response.has_focus() {
        Stroke::new(2.0, t.accent)
    } else {
        Stroke::new(1.0, if response.hovered() { t.text_muted } else { t.border })
    };
    p.rect_stroke(r, 3.0, border, StrokeKind::Inside);
    let color = if used.is_some() { t.text_muted } else { t.text };
    let font = FontId::proportional(12.0);
    let label = p.text(r.left_center() + vec2(7.0, 0.0), Align2::LEFT_CENTER, &item.label, font.clone(), color);
    if let Some(n) = item.mode {
        let mode = quick_modes(fw).get(n).copied().unwrap_or("–");
        p.text(label.right_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, mode, font.clone(), t.text_muted);
    }
    if used.is_some() {
        p.text(r.right_center() - vec2(12.0, 0.0), Align2::CENTER_CENTER, "✓", font, t.accent);
    }
    let mut hint = item.hint.clone();
    if used.is_some() {
        hint += &format!(" {}", tr!("(on the grid: click to select it)"));
    }
    if locked {
        hint += &format!(" {}", tr!("(grid locked)"));
    } else {
        hint += &format!("\n{}", tr!("Drag onto the grid, or double-click to add it"));
    }

    let enter = response.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let at = ui.input(|i| i.pointer.latest_pos());
    let asked = if !locked && (response.double_clicked() || enter) {
        Some(Asked::Add(item.clone()))
    } else if response.drag_stopped_by(egui::PointerButton::Primary) {
        at.map(|p| Asked::Dropped(item.clone(), p))
    } else if response.dragged_by(egui::PointerButton::Primary) {
        at.map(|p| Asked::Held(item.clone(), p))
    } else {
        used.filter(|_| response.clicked()).map(|u| Asked::Show(u.key.clone()))
    };
    let cursor = if locked { egui::CursorIcon::Default } else { egui::CursorIcon::Grab };
    response.on_hover_cursor(cursor).on_hover_text(hint);
    asked
}

/// A quick mode, or one mode of one firmware for good.
fn mode_list(ui: &mut Ui, tile: &mut GridTile) {
    let quick = |n: usize| {
        let of = |fw| quick_modes(fw).get(n).copied().unwrap_or("–");
        tr!(
            "Quick {n} ({plane} / {copter})",
            n = n + 1,
            plane = of(Firmware::ArduPlane),
            copter = of(Firmware::ArduCopter)
        )
    };
    let shown = match tile.quick() {
        Some(n) => quick(n),
        None => tile.mode.clone().unwrap_or_default(),
    };
    ui.horizontal(|ui| {
        ui.label(tr!("flight mode" => "Mode"));
        let list = egui::ComboBox::from_id_salt("mode").selected_text(shown).width(200.0).truncate().height(400.0);
        list.show_ui(ui, |ui| {
            ui.label(small(tr!("Quick mode (follows the vehicle type)")).strong());
            for n in 0..QUICK_SLOTS {
                if ui.selectable_label(tile.quick() == Some(n), quick(n)).clicked() {
                    tile.mode = Some(format!("quick:{n}"));
                }
            }
            let firmwares = [
                (Firmware::ArduPlane, tr!("kind of vehicle" => "Plane")),
                (Firmware::ArduCopter, tr!("kind of vehicle" => "Copter")),
                (Firmware::ArduRover, tr!("kind of vehicle" => "Rover")),
                (Firmware::ArduSub, tr!("kind of vehicle: submarine" => "Sub")),
                (Firmware::Px4, "PX4"),
            ];
            for (fw, name) in firmwares {
                ui.label(small(tr!("Always this mode: {firmware}", firmware = name)).strong());
                for m in modes::modes(fw) {
                    let on = tile.mode.as_deref() == Some(m.name);
                    if ui.push_id(name, |ui| ui.selectable_label(on, m.name).clicked()).inner {
                        tile.mode = Some(m.name.into());
                    }
                }
            }
        });
    });
}

fn dashed(p: &egui::Painter, r: Rect, s: Stroke) {
    let r = r.shrink(0.5);
    let line = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    p.extend(egui::Shape::dashed_line(&line, s, 3.0, 3.0));
}

/// Where something would go, and whether it can.
fn ghost(ui: &Ui, r: Rect, ok: bool) {
    let t = theme::of(ui.ctx());
    let c = if ok { t.accent } else { t.danger };
    ui.painter().rect(r, 3.0, c.gamma_multiply(0.18), Stroke::new(2.0, c), StrokeKind::Inside);
}

/// A word on a patch of color.
#[expect(clippy::too_many_arguments)]
fn tag(p: &egui::Painter, at: Pos2, align: Align2, text: &str, font: FontId, color: Color32, fill: Color32, border: Option<Color32>) {
    let g = p.layout_no_wrap(text.into(), font, color);
    let r = align.anchor_size(at, g.size() + vec2(10.0, 2.0));
    let r = if border.is_some() { r.expand(5.0) } else { r };
    p.rect(r, 3.0, fill, Stroke::new(1.0, border.unwrap_or(fill)), StrokeKind::Inside);
    p.galley(r.center() - g.size() / 2.0, g, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::UiBuilder;
    use mcs_vehicle::vehicle::VehicleState;

    #[test]
    fn a_used_button_is_known() {
        let mut g = Grid::default();
        let own = LogicControl::new("cam", "Camera", ControlType::Button);
        let bank = bank(&[own]);
        assert_eq!(bank.iter().filter(|i| i.kind == Kind::Mode).count(), QUICK_SLOTS);
        let missing: Vec<_> = bank.iter().filter(|i| i.on(&g).is_none()).map(|i| i.kind).collect();
        assert_eq!(missing, [Kind::Heading, Kind::CurrentMode, Kind::Joystick, Kind::Control]);
        let third = bank.iter().find(|i| i.mode == Some(2)).unwrap();
        let key = third.on(&g).unwrap().key.clone();
        g.tiles.iter_mut().find(|t| t.key == key).unwrap().mode = Some("RTL".into());
        assert!(third.on(&g).is_none(), "a fixed mode is no quick mode");
        g.tiles.push(third.tile(Cells { x: 3, y: 9, w: 1, h: 1 }));
        assert!(third.on(&g).is_some());
        let camera = bank.iter().find(|i| i.control.is_some()).unwrap();
        g.tiles.push(camera.tile(Cells { x: 3, y: 4, w: 1, h: 1 }));
        assert_eq!(camera.on(&g).and_then(|t| t.control.as_deref()), Some("cam"));
    }

    /// Every way the page and the panel are drawn, with no panic, and the picture sends nothing.
    #[test]
    fn it_draws() {
        let ctx = egui::Context::default();
        theme::set_fonts(&ctx);
        let commands = mcs_pages::Commands {
            hub: Arc::new(mcs_vehicle::hub::Hub::new(|_| {})),
            inbox: Default::default(),
            transfer: Default::default(),
        };
        let mut kept = Settings::default();
        let other = kept.add_preset(MAIN).unwrap();
        kept.set_vehicle(&other, VehicleClass::Copter, true);
        let (mut e, mut shown) = (Editor::default(), Tiles::default());
        for class in [None, Some(VehicleClass::Copter), Some(VehicleClass::Plane), Some(VehicleClass::Sub)] {
            let v: Option<VehicleState> = class.map(tiles::sample);
            for key in [None, Some("heading-0-0"), Some("mode-0-8"), Some("reboot-1-0"), Some("arm-0-1")] {
                e.selected = key.map(Into::into);
                e.chosen = None;
                for _ in 0..2 {
                    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                        e.page(ui, &mut kept, v.as_ref(), &commands, None);
                    });
                    out.textures_delta.clear();
                }
            }
            let Some(v) = &v else { continue };
            let view = View {
                v,
                items: &[],
                commands: &commands,
                params: None,
                joystick: None,
                link: 1,
                live: true,
            };
            for size in [vec2(300.0, 100.0), vec2(20.0, 5.0), vec2(900.0, 900.0)] {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let b = UiBuilder::new().max_rect(Rect::from_min_size(Pos2::ZERO, size));
                    ui.scope_builder(b, |ui| shown.ui(ui, ui.max_rect(), kept.grid(MAIN), &view, &mut 3));
                });
                out.textures_delta.clear();
            }
        }
    }

    /// The page under a pointer.
    struct Hand {
        ctx: egui::Context,
        commands: mcs_pages::Commands,
        kept: Settings,
        editor: Editor,
        /// The texts drawn in the last frame, and where.
        seen: Vec<(String, Rect)>,
        time: f64,
    }

    impl Hand {
        fn new() -> Self {
            let ctx = egui::Context::default();
            theme::set_fonts(&ctx);
            let mut h = Self {
                ctx,
                commands: mcs_pages::Commands {
                    hub: Arc::new(mcs_vehicle::hub::Hub::new(|_| {})),
                    inbox: Default::default(),
                    transfer: Default::default(),
                },
                kept: Settings::default(),
                editor: Editor::default(),
                seen: Vec::new(),
                time: 0.0,
            };
            h.frame(vec![]);
            h.frame(vec![]);
            h
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            self.time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1600.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut out = self.ctx.run_ui(input, |ui| {
                self.editor.page(ui, &mut self.kept, None, &self.commands, None);
            });
            out.textures_delta.clear();
            self.seen.clear();
            for s in out.shapes {
                if let egui::Shape::Text(t) = s.shape {
                    self.seen.push((t.galley.text().into(), t.galley.rect.translate(t.pos.to_vec2())));
                }
            }
        }

        /// This text in the bank or, `on_grid`, right of it.
        fn at(&self, text: &str, on_grid: bool) -> Pos2 {
            let mut all = self.seen.iter().filter(|(s, r)| s == text && (r.left() > 240.0) == on_grid);
            all.next().unwrap_or_else(|| panic!("{text} isn't shown")).1.center()
        }

        fn drag(&mut self, from: Pos2, to: Pos2) {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.time += 1.0;
            self.frame(vec![egui::Event::PointerMoved(from)]);
            self.frame(vec![button(from, true)]);
            for i in 1..=4 {
                self.frame(vec![egui::Event::PointerMoved(from.lerp(to, i as f32 / 4.0))]);
            }
            self.frame(vec![button(to, false)]);
            self.frame(vec![]);
        }

        fn of(&self, kind: Kind) -> Vec<Cells> {
            self.kept.grid(MAIN).tiles.iter().filter(|t| t.kind == kind).map(GridTile::cells).collect()
        }
    }

    #[test]
    fn tiles_are_dragged() {
        let mut h = Hand::new();
        let cell = |x, y, w, h| Cells { x, y, w, h };
        let step = vec2(153.0, 34.0);
        let reboot = h.at("Reboot Vehicle", true);
        h.drag(reboot, reboot + vec2(step.x, 0.0));
        assert_eq!(h.of(Kind::Reboot), [cell(2, 0, 1, 1)]);
        assert!(toast::texts(&h.ctx).is_empty());

        let reboot = h.at("Reboot Vehicle", true);
        h.drag(reboot, reboot + vec2(0.0, step.y));
        assert_eq!(h.of(Kind::Reboot), [cell(2, 0, 1, 1)], "the armed indicator is there");
        assert!(!toast::texts(&h.ctx).is_empty());

        let corner = reboot + vec2(step.x / 2.0 - 5.0, 12.0);
        h.drag(corner, corner + vec2(step.x, 0.0));
        assert_eq!(h.of(Kind::Reboot), [cell(2, 0, 2, 1)]);

        let bank = h.at("Heading", false);
        h.drag(h.at("Reboot Vehicle", true), bank);
        assert!(h.of(Kind::Reboot).is_empty(), "dragged onto the bank: gone");

        // From the bank: at its usual size where it fits.
        h.drag(h.at("Current mode", false), reboot);
        assert_eq!(h.of(Kind::CurrentMode), [cell(2, 0, 2, 1)]);
        h.drag(h.at("Reboot Vehicle", false), bank + vec2(0.0, 1.0));
        assert!(h.of(Kind::Reboot).is_empty(), "let go outside the grid");

        h.kept.lock(true);
        h.frame(vec![]);
        let before = h.kept.clone();
        h.drag(h.at("Restart Mission", true), h.at("Restart Mission", true) + vec2(step.x, 0.0));
        h.drag(h.at("Reboot Vehicle", false), reboot - vec2(step.x, 0.0));
        assert!(h.kept == before, "locked");
    }
}
