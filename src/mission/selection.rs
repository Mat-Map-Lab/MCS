//! What can be done with the selected items: one list for the Edit menu, the table's right-click
//! menu and the map's.

use eframe::egui::{Button, Ui};
use mcs_mission::MissionKind;
use mcs_ui::tr;

use crate::plan::Plan;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Reverse,
    Swap,
    Shortest,
    Unlock,
    Delete,
}

impl Action {
    pub const ALL: [Self; 5] = [Self::Reverse, Self::Swap, Self::Shortest, Self::Unlock, Self::Delete];

    pub fn name(self) -> &'static str {
        match self {
            Self::Reverse => tr!("Reverse selected"),
            Self::Swap => tr!("Swap selected"),
            Self::Shortest => tr!("Shortest route"),
            Self::Unlock => tr!("Unlock selected"),
            Self::Delete => tr!("Delete selected"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Reverse => tr!("Reverse the order of the selected rows"),
            Self::Swap => tr!("Swap the two selected rows"),
            Self::Shortest => tr!("Shortest path through the selected rows (a survey is one stop, flown from its best corner)"),
            Self::Unlock => tr!("Remove the locks of the selected rows, and let them go from their runway"),
            Self::Delete => tr!("Delete every selected item, of every list"),
        }
    }

    /// Whether it does something with what is selected in this list (Delete: in any).
    pub fn applies(self, plan: &Plan, k: MissionKind) -> bool {
        let mission = k == MissionKind::Mission;
        match self {
            Self::Reverse => plan.picked(k).len() >= 3,
            Self::Swap => plan.picked(k).len() == 2,
            Self::Shortest => mission && plan.can_shorten(),
            Self::Unlock => {
                let locked = |r: &crate::plan::Item| !r.locks.is_empty() || r.runway.is_some();
                mission && plan.rows().iter().any(|r| plan.selected().contains(&r.uid) && locked(r))
            }
            Self::Delete => plan.selected_counts().iter().any(|n| *n > 0),
        }
    }

    pub fn run(self, plan: &mut Plan, k: MissionKind) {
        match self {
            Self::Reverse | Self::Swap => plan.reverse_selected(k),
            Self::Shortest => plan.shortest_route(),
            Self::Unlock => {
                let uids = plan.selected().clone();
                plan.clear_locks(&uids);
            }
            Self::Delete => plan.delete_selected(),
        }
    }
}

/// Those that apply, in a right-click menu. `on_map`: there a locked survey isn't changed.
pub fn items(ui: &mut Ui, plan: &mut Plan, k: MissionKind, on_map: bool) {
    let n: usize = plan.selected_counts().iter().sum();
    if n == 0 {
        return;
    }
    ui.weak(tr!("{selRows} selected", selRows = n));
    let locked = on_map && plan.selects_locked();
    for a in Action::ALL.into_iter().filter(|a| a.applies(plan, k)).collect::<Vec<_>>() {
        // A survey's rows have no locks of their own to take off.
        let button = ui.add_enabled(!locked || a == Action::Unlock, Button::new(a.name()));
        let why = tr!("A locked survey is among them: unlock it first");
        if button.on_hover_text(a.hint()).on_disabled_hover_text(why).clicked() {
            a.run(plan, k);
            ui.close();
        }
    }
}
