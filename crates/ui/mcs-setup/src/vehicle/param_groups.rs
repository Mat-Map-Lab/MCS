//! VEHICLE > Param Groups, and its panel (src/vehicle/ParamGroupsPanel.tsx): the user's own lists
//! of parameters, to tune together.

use egui::{self, Button, CornerRadius, FontId, Margin, RichText, Stroke, Ui, UiBuilder, vec2};
use mcs_ui::tr;

use super::grid::{self, Grid};
use super::tree::{Rename, separator, write_button};
use mcs_pages::params::{GROUPS, MOST_GROUPS, Params, View, groups};
use mcs_platform::settings::Key;
use mcs_ui::confirm::{Confirm, How};
use mcs_ui::theme;

const TAB: Key<usize> = Key::new("params.groupTab", || 0);

#[derive(Default)]
pub struct ParamGroups {
    selected: Option<String>,
    /// The name of the group shown: one deleted in another copy moves it.
    shown: Option<String>,
    renaming: Option<Rename>,
}

impl ParamGroups {
    fn go(&mut self, tab: &Key<usize>, i: usize) {
        tab.set(&i);
        self.shown = None;
    }

    /// The group shown, by where it is now.
    fn current(&mut self, tab: &Key<usize>, all: &[mcs_pages::params::Group]) -> usize {
        let mut i = tab.get().min(all.len().saturating_sub(1));
        if let Some(was) = &self.shown
            && all.get(i).is_none_or(|g| g.name != *was)
            && let Some(now) = all.iter().position(|g| g.name == *was)
        {
            tab.set(&now);
            i = now;
        }
        self.shown = all.get(i).map(|g| g.name.clone());
        i
    }

    /// `copy`: of the panel; the page is the first.
    pub fn ui(&mut self, ui: &mut Ui, params: &Params, p: &View, copy: &str) {
        let t = theme::of(ui.ctx());
        let all = GROUPS.get();
        let tab = TAB.at(copy);
        let current = self.current(&tab, &all);
        let group = all.get(current);
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        egui::Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 26.0;
                self.tabs(ui, &all, current, &tab);
                separator(ui);
                write_button(
                    ui,
                    params,
                    p,
                    tr!("Write all highlighted changes to the vehicle (also changes made outside this group)"),
                );
                let names = || group.iter().flat_map(|g| &g.params).map(String::as_str);
                let pending = names().any(|n| p.pending.contains_key(n)) && p.writing.is_none();
                let b = ui.add_enabled(pending, Button::new(tr!("Discard group changes")).min_size(vec2(0.0, 26.0)));
                if b.on_hover_text(tr!("Forget the unwritten changes to this group's parameters")).clicked() {
                    params.discard(names());
                }
                separator(ui);
                let room = all.len() < MOST_GROUPS;
                let b = ui.add_enabled(room, Button::new(tr!("+ New group")).min_size(vec2(0.0, 26.0)));
                let most = tr!("At most {maxGroups} groups", maxGroups = MOST_GROUPS);
                if b.on_hover_text(tr!("Add an empty group and name it")).on_disabled_hover_text(most).clicked()
                    && let Some(i) = groups::add()
                {
                    self.go(&tab, i);
                    self.renaming = Some(Rename::new(i));
                }
                ui.add_enabled_ui(group.is_some(), |ui| {
                    let name = group.map_or("", |g| g.name.as_str());
                    let ask = Confirm {
                        id: ui.scope_id().with(("delete", current, name)),
                        label: tr!("Delete group"),
                        question: &tr!("Delete \"{name}\"?", name),
                        how: How::As("delete"),
                        fill: t.danger_dim,
                        border: t.danger,
                        size: vec2(150.0, 26.0),
                    };
                    let hint = tr!("Delete the group \"{name}\" (its parameters and their values are not changed)", name);
                    if ask.ui(ui, &hint) {
                        groups::delete(current);
                        self.renaming = None;
                        self.go(&tab, current.saturating_sub(1));
                    }
                });
            });
        });
        let line = Stroke::new(1.0, t.border);
        ui.painter().hline(ui.max_rect().x_range(), ui.min_rect().bottom() + 0.5, line);
        ui.add_space(1.0);

        let (mut rows, mut missing) = (Vec::new(), Vec::new());
        for n in group.iter().flat_map(|g| &g.params) {
            if p.list.param(n).is_some() {
                rows.push(n.clone());
            } else if !p.list.params.is_empty() {
                missing.push(n.as_str());
            }
        }
        let empty = match group {
            None => tr!("No groups: press + New group.").to_string(),
            Some(_) if p.list.params.is_empty() => {
                tr!("No parameters read yet (Refresh Params on VEHICLE > Full Parameter Tree, or connect a vehicle).").into()
            }
            Some(g) if !g.params.is_empty() => tr!("None of this group's parameters are on this vehicle.").into(),
            Some(g) => tr!(
                "\"{name}\" is empty: right-click a parameter in any parameter list and choose \"Add to {name}\".",
                name = g.name
            ),
        };
        let (mut list, below) = grid::with_detail(ui);
        if !missing.is_empty() {
            list.max.y -= 20.0;
            let at = egui::Rect::from_min_max(egui::pos2(list.left(), list.bottom()), egui::pos2(list.right(), list.bottom() + 20.0));
            ui.scope_builder(UiBuilder::new().max_rect(at.shrink2(vec2(8.0, 2.0))), |ui| {
                let text = tr!("Not on this vehicle: {missingList}", missingList = missing.join(", "));
                let text = RichText::new(text).size(11.0).color(t.text_muted);
                ui.add(egui::Label::new(text).truncate());
            });
        }
        ui.scope_builder(UiBuilder::new().id_salt(("list", current)).max_rect(list), |ui| {
            let g = Grid {
                params,
                p,
                rows: &rows,
                selected: &mut self.selected,
                empty: &empty,
                top: false,
            };
            g.ui(ui);
        });
        grid::detail(ui, below, params, p, self.selected.as_deref());
    }

    fn tabs(&mut self, ui: &mut Ui, all: &[mcs_pages::params::Group], current: usize, tab: &Key<usize>) {
        let t = theme::of(ui.ctx());
        ui.spacing_mut().item_spacing.x = 2.0;
        let mut done = false;
        for (i, g) in all.iter().enumerate() {
            if let Some(r) = self.renaming.as_mut().filter(|r| r.group == i) {
                done = r.ui(ui, 110.0);
                continue;
            }
            let on = i == current;
            let mut text = egui::text::LayoutJob::default();
            let font = if on { theme::bold(t.font_size) } else { FontId::proportional(t.font_size) };
            text.append(&g.name, 0.0, egui::TextFormat::simple(font, t.text));
            let small = egui::TextFormat::simple(FontId::proportional(11.0), t.text_muted);
            text.append(&g.params.len().to_string(), 6.0, small);
            let top = CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 };
            let b = Button::new(text).fill(if on { t.bg_raised } else { t.bg_panel }).corner_radius(top);
            let r = ui.add(b.min_size(vec2(0.0, 26.0))).on_hover_text(tr!("Double-click to rename"));
            if on {
                ui.painter().hline(r.rect.x_range(), r.rect.bottom() - 0.5, Stroke::new(1.0, t.accent));
            }
            if r.double_clicked() {
                self.renaming = Some(Rename::new(i));
            } else if r.clicked() {
                self.go(tab, i);
            }
        }
        if done {
            self.renaming = None;
        }
        if let Some(g) = all.get(current) {
            let r = ui.add(Button::new("✎").min_size(vec2(26.0, 26.0)));
            if r.on_hover_text(tr!("Rename \"{name}\"", name = g.name)).clicked() {
                self.renaming = Some(Rename::new(current));
            }
        }
        ui.spacing_mut().item_spacing.x = 6.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_deleted_elsewhere_moves_the_one_shown() {
        let groups = |names: &str| -> Vec<_> {
            let one = |name: char| mcs_pages::params::Group {
                name: name.into(),
                params: vec![],
            };
            names.chars().map(one).collect()
        };
        let (tab, mut panel) = (TAB.at("deleted elsewhere"), ParamGroups::default());
        panel.go(&tab, 2);
        assert_eq!(panel.current(&tab, &groups("ABC")), 2);
        assert_eq!(panel.current(&tab, &groups("BC")), 1, "still C");
        assert_eq!(panel.current(&tab, &groups("BD")), 1, "renamed");
        panel.go(&tab, 0);
        assert_eq!(panel.current(&tab, &groups("BD")), 0, "picked here");
        assert_eq!(panel.current(&tab, &groups("D")), 0, "it is gone");
    }
}
