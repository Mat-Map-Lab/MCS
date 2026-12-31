//! Loading a profile: asked for on the Profiles page, done by the app between two frames, when
//! nothing else holds what it changes.

use mcs_ui::tr;
use std::sync::{Arc, Mutex};

use eframe::egui::{Context, Id};
use mcs_param_docs::param_meta;

use super::parts::DOCS;
use super::{Plan, here};
use crate::connection::away;
use crate::{App, data_dir, params, services, settings_ui, theme, units};

/// What came in and what couldn't, for the page.
#[derive(Clone, Default)]
pub struct Note {
    pub name: String,
    pub applied: Vec<String>,
    pub warnings: Vec<String>,
}

type Asked = Arc<Mutex<Option<(String, Plan)>>>;

fn asked() -> Id {
    Id::unique("profile to load")
}

fn noted() -> Id {
    Id::unique("profile loaded")
}

pub fn ask(ctx: &Context, name: String, plan: Plan) {
    ctx.data_mut(|d| d.insert_temp::<Asked>(asked(), Arc::new(Mutex::new(Some((name, plan))))));
    ctx.request_repaint();
}

pub fn note(ctx: &Context) -> Option<Note> {
    ctx.data(|d| d.get_temp(noted()))
}

pub fn close_note(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<Note>(noted()));
}

impl App<'_> {
    pub(crate) fn load_profile(&mut self, ctx: &Context) {
        let Some(asked) = ctx.data_mut(|d| d.remove_temp::<Asked>(asked())) else {
            return;
        };
        let Some((name, plan)) = asked.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        self.apply_profile(ctx, name, plan);
    }

    pub(crate) fn apply_profile(&mut self, ctx: &Context, name: String, plan: Plan) {
        let logic = services::logic::of(ctx);
        let mut note = Note {
            name,
            applied: plan.applied,
            warnings: plan.warnings,
        };
        // The maps in use would save where they look now over what is loaded.
        self.maps.forget_all();
        here::write(&plan.writes, &mut self.dock);
        match (plan.logic, logic) {
            (Some(new), Some(l)) if l.is_loaded() => {
                // The buttons first: functions name them.
                l.set_controls(new.controls);
                l.set_rules(new.rules);
            }
            (Some(_), _) => note
                .warnings
                .push(tr!("Logic functions: not loaded, the ones here couldn't be read yet.").into()),
            _ => {}
        }
        self.failed.clear();
        self.guards.layouts_reset();
        self.services.reload();
        if let Some(later) = settings_ui::link::reload(&self.commands.hub) {
            note.warnings.push(later.into());
        }
        data_dir::look(ctx);
        data_dir::change_terrain(ctx);
        theme::apply_saved(ctx);
        units::apply(ctx);
        self.dock.save();
        ctx.data_mut(|d| d.insert_temp(noted(), note.clone()));
        ctx.request_repaint();
        if plan.docs.is_empty() {
            return;
        }
        let (files, ctx2) = (plan.docs, ctx.clone());
        drop(away(ctx, move || {
            match param_meta::import(&params::docs_folder(), &files) {
                Ok(n) => {
                    let part = note.applied.iter_mut().filter(|a| *a == DOCS.name.tr());
                    part.for_each(|a| *a = tr!("{a}: {n} new or newer dictionary" | "{a}: {n} new or newer dictionaries" % n, a = &*a));
                }
                Err(e) => note.warnings.push(tr!("Parameter dictionary: {error}", error = e)),
            }
            // Not over a later one's.
            ctx2.data_mut(|d| {
                if d.get_temp::<Note>(noted()).is_some_and(|n| n.name == note.name) {
                    d.insert_temp(noted(), note);
                }
            });
        }));
    }
}
