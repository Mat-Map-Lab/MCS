//! SETTINGS > General > Theme (src/system/ThemeSettings.tsx): choose one, change its colors live,
//! keep it under a name, share it as a file.

use mcs_ui::tr;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui::{self, Color32, ComboBox, Id, RichText, Ui, vec2};
use serde::{Deserialize, Serialize};

use crate::confirm::{Confirm, How};
use crate::setup_screen::{note, section};
use crate::theme::{self, BUILTIN, CURRENT, Named, OWN, VARS};
use crate::toast;

/// What an .mcstheme file holds (the app's).
#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    theme: Named,
}

const FORMAT: &str = "mcs-theme";

#[derive(Default)]
pub struct ThemeSection {
    /// The name being typed for "Save as preset…".
    naming: Option<String>,
    /// A file being chosen and read.
    import: Option<Receiver<Option<Result<Named, String>>>>,
}

fn all() -> Vec<Named> {
    let built = BUILTIN.iter().map(|(name, t)| Named::new(name, *t));
    built.chain(OWN.get()).collect()
}

/// Keep the theme in use under this name, and use it.
fn save(name: &str) -> Result<String, String> {
    let name: String = name.trim().chars().take(60).collect();
    if theme::is_builtin(&name) {
        return Err(tr!("\"{n}\" is a built-in theme: choose another name.", n = name));
    }
    let new = Named::new(&name, CURRENT.get().theme());
    let mut own = OWN.get();
    let before = own.len();
    own.retain(|p| !p.name.eq_ignore_ascii_case(&name));
    let replaced = own.len() < before;
    own.push(new.clone());
    OWN.set(&own);
    CURRENT.set(&new);
    Ok(if replaced {
        tr!("Updated the preset \"{name}\".", name)
    } else {
        tr!("Saved the preset \"{name}\".", name)
    })
}

fn read(path: &PathBuf) -> Result<Named, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let f: File = serde_json::from_str(&text).map_err(|_| tr!("this isn't an MCS theme file"))?;
    if f.format != FORMAT {
        return Err(tr!("this isn't an MCS theme file").into());
    }
    let name = if f.theme.name.trim().is_empty() { "Custom" } else { f.theme.name.trim() };
    Ok(Named::new(name, f.theme.theme()))
}

fn dialog() -> crate::platform::FileDialog {
    crate::platform::FileDialog::new().add_filter(mcs_ui::bidi::unmarked(tr!("MCS theme")), &["mcstheme", "json"])
}

impl ThemeSection {
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.import else { return };
        let done = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok(d) => d,
            Err(TryRecvError::Disconnected) => None,
        };
        self.import = None;
        match done {
            None => {}
            Some(Err(e)) => toast::bad(ctx, tr!("Not loaded: {error}", error = e)),
            Some(Ok(mut t)) => {
                let name = t.name.clone();
                let taken = theme::is_builtin(&name);
                if taken {
                    t.name = format!("{name} (imported)");
                }
                CURRENT.set(&t);
                match save(&t.name) {
                    Err(e) => toast::bad(ctx, e),
                    Ok(_) if taken => toast::info(
                        ctx,
                        tr!("Loaded \"{name}\" as \"{imported}\" (a built-in theme has that name).", name, imported = t.name),
                    ),
                    Ok(_) => toast::info(ctx, tr!("Loaded the theme \"{name}\" and added it to your presets.", name)),
                }
            }
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        section(ui, tr!("Theme"), |ui| {
            note(
                ui,
                tr!("The colors of MCS's windows, menus and panels. Changes show straight away and are kept. The HUD and the maps keep their own colors."),
            );
            ui.add_space(8.0);
            let now = CURRENT.get();
            let preset = all().into_iter().find(|p| p.name == now.name);
            choose(ui, &now, preset.as_ref());
            ui.add_space(4.0);
            self.actions(ui, &now);
            ui.add_space(4.0);
            looks(ui, &now);
            colors(ui, &now);
        });
    }

    fn actions(&mut self, ui: &mut Ui, now: &Named) {
        let t = theme::of(ui.ctx());
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            let Some(name) = &mut self.naming else {
                let b = theme::colored(tr!("Save as preset…"), t.accent_dim, t.accent);
                if ui
                    .add(b)
                    .on_hover_text(tr!("Keep these colors under a name, to pick them again later"))
                    .clicked()
                {
                    self.naming = Some(if theme::is_builtin(&now.name) { String::new() } else { now.name.clone() });
                }
                if OWN.get().iter().any(|p| p.name == now.name) {
                    let b = Confirm {
                        id: Id::unique("delete-theme").with(&now.name),
                        label: tr!("Delete preset"),
                        question: tr!("Delete it?"),
                        how: How::As("delete"),
                        fill: t.bg_raised,
                        border: t.border,
                        size: vec2(110.0, 24.0),
                    };
                    if b.ui(ui, "") {
                        let mut own = OWN.get();
                        own.retain(|p| p.name != now.name);
                        OWN.set(&own);
                        let text = tr!(
                            "Deleted the preset \"{name}\" (its colors stay in use until you pick another theme).",
                            name = now.name
                        );
                        toast::info(&ctx, text);
                    }
                }
                ui.add_space(24.0);
                self.files(ui, now);
                return;
            };
            let field = ui.add(egui::TextEdit::singleline(name).hint_text(tr!("Preset name")).desired_width(200.0));
            let key = |k| ui.input(|i| i.key_pressed(k));
            let (enter, escape) = (field.lost_focus() && key(egui::Key::Enter), key(egui::Key::Escape));
            let b = theme::colored(tr!("Save"), t.accent_dim, t.accent);
            let clicked = ui.add_enabled(!name.trim().is_empty(), b).clicked();
            if (clicked || enter) && !name.trim().is_empty() {
                match save(name) {
                    Ok(text) => {
                        toast::info(&ctx, text);
                        self.naming = None;
                    }
                    Err(e) => toast::bad(&ctx, e),
                }
            } else if ui.button(tr!("Cancel")).clicked() || escape {
                self.naming = None;
            }
        });
    }

    fn files(&mut self, ui: &mut Ui, now: &Named) {
        let ctx = ui.ctx().clone();
        let hint = tr!("Load a theme from an .mcstheme file (it is also added to your presets)");
        if ui
            .add_enabled(self.import.is_none(), egui::Button::new(tr!("Import…")))
            .on_hover_text(hint)
            .clicked()
        {
            let work = |picked: Option<PathBuf>| picked.map(|p| read(&p));
            self.import = Some(crate::connection::away_asking(dialog().open(), &ctx, work));
        }
        let hint = tr!("Save these colors to an .mcstheme file, e.g. to use on another PC");
        if ui.button(tr!("Export…")).on_hover_text(hint).clicked() {
            let file = File {
                format: FORMAT.into(),
                version: 1,
                theme: Named::new(&now.name, now.theme()),
            };
            let clean: String = now.name.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
            let to = ctx.clone();
            let ask = dialog().set_file_name(format!("{clean}.mcstheme")).save();
            crate::connection::away_asking(ask, &ctx, move |picked| {
                let Some(path) = picked else { return };
                let text = serde_json::to_string_pretty(&file).unwrap_or_default();
                match mcs_util::file::write_whole(&path, text.as_bytes()) {
                    Ok(()) => toast::info(&to, tr!("Saved to {file}.", file = path.file_name().unwrap_or_default().to_string_lossy())),
                    Err(e) => toast::bad(&to, tr!("Not saved: {error}", error = e)),
                }
            });
        }
    }
}

fn label(ui: &mut Ui, text: &str) {
    let color = theme::of(ui.ctx()).text_muted;
    let left = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(vec2(64.0, 20.0), left, |ui| {
        ui.set_min_width(64.0);
        ui.label(RichText::new(text).color(color));
    });
}

fn choose(ui: &mut Ui, now: &Named, preset: Option<&Named>) {
    ui.horizontal(|ui| {
        label(ui, tr!("Theme"));
        ComboBox::from_id_salt("theme")
            .width(220.0)
            .selected_text(theme::shown_name(&now.name))
            .show_ui(ui, |ui| {
                for (i, p) in all().iter().enumerate() {
                    if i == 0 {
                        ui.weak(tr!("Built-in"));
                    } else if i == BUILTIN.len() {
                        ui.weak(tr!("Your themes"));
                    }
                    if ui.selectable_label(p.name == now.name, theme::shown_name(&p.name)).clicked() {
                        CURRENT.set(p);
                    }
                }
            });
        if let Some(p) = preset.filter(|p| p.theme() != now.theme()) {
            ui.weak(tr!("theme colors changed" => "edited"))
                .on_hover_text(tr!("The colors were changed: save them as a preset to keep them under a name"));
            let hint = tr!("Back to the colors of \"{presetName}\"", presetName = theme::shown_name(&p.name));
            if ui.button(tr!("Undo changes")).on_hover_text(hint).clicked() {
                CURRENT.set(p);
            }
        }
    });
}

fn looks(ui: &mut Ui, now: &Named) {
    let t = now.theme();
    let mut new = t;
    ui.horizontal(|ui| {
        label(ui, tr!("Controls"));
        let name = |light| {
            if light {
                tr!("color scheme" => "Light")
            } else {
                tr!("color scheme" => "Dark")
            }
        };
        ComboBox::from_id_salt("scheme").width(80.0).selected_text(name(t.light)).show_ui(ui, |ui| {
            for light in [false, true] {
                ui.selectable_value(&mut new.light, light, name(light));
            }
        });
        ui.add_space(12.0);
        label(ui, tr!("Text size"));
        let name = |n: f32| {
            if n == theme::DEFAULT.font_size {
                tr!("{n} px (default)", n)
            } else {
                format!("{n} px")
            }
        };
        ComboBox::from_id_salt("size").width(110.0).selected_text(name(t.font_size)).show_ui(ui, |ui| {
            for n in [12.0, 13.0, 14.0, 15.0, 16.0] {
                ui.selectable_value(&mut new.font_size, n, name(n));
            }
        });
    });
    if new != t {
        CURRENT.set(&Named::new(&now.name, new));
    }
}

fn colors(ui: &mut Ui, now: &Named) {
    let (t, mut new) = (now.theme(), now.theme());
    let columns = ((ui.available_width() / 276.0) as usize).max(1);
    for group in VARS.chunk_by(|a, b| a.group == b.group) {
        let Some(first) = group.first() else { continue };
        ui.add_space(10.0);
        ui.label(RichText::new(first.group.tr()).font(theme::semibold(t.font_size)));
        crate::setup_screen::rule(ui);
        for line in group.chunks(columns) {
            ui.horizontal(|ui| {
                for v in line {
                    color_row(ui, v, (v.of)(&mut new));
                }
            });
        }
    }
    if new != t {
        CURRENT.set(&Named::new(&now.name, new));
    }
}

/// A swatch that opens a picker, its name, and its code to type.
fn color_row(ui: &mut Ui, v: &theme::Var, c: &mut Color32) {
    let left = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(vec2(264.0, 24.0), left, |ui| {
        ui.set_min_width(264.0);
        ui.spacing_mut().interact_size = vec2(34.0, 22.0);
        egui::color_picker::color_edit_button_srgba(ui, c, egui::color_picker::Alpha::Opaque);
        let r = ui.allocate_ui_with_layout(vec2(146.0, 22.0), left, |ui| {
            ui.set_min_width(146.0);
            ui.label(v.label.tr())
        });
        let r = r.inner;
        if !v.hint.tr().is_empty() {
            r.on_hover_text(v.hint.tr());
        }
        let id = Id::unique("theme-hex").with(v.key);
        let mut text: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| theme::to_hex(*c));
        let bad = theme::from_hex(&text).is_none();
        let field = egui::TextEdit::singleline(&mut text).id(id.with("field")).char_limit(7).desired_width(68.0);
        let field = field.font(egui::TextStyle::Monospace);
        let r = ui.add(if bad { field.text_color(theme::of(ui.ctx()).danger_text) } else { field });
        if r.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, text));
        } else if r.lost_focus() {
            ui.data_mut(|d| d.remove::<String>(id));
            if let Some(new) = theme::from_hex(&text).filter(|_| !ui.input(|i| i.key_pressed(egui::Key::Escape))) {
                *c = new;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_file_is_checked() {
        let path = std::env::temp_dir().join(format!("mcs-native-{}.mcstheme", std::process::id()));
        std::fs::write(
            &path,
            r##"{"format":"mcs-theme","version":1,"theme":{"name":" Mine ","scheme":"light","fontSize":99,"colors":{"bg":"#010203"}}}"##,
        )
        .unwrap();
        let t = read(&path).unwrap();
        assert_eq!((t.name.as_str(), t.theme().bg, t.theme().font_size), ("Mine", Color32::from_rgb(1, 2, 3), 14.0));
        std::fs::write(&path, "{\"format\":\"other\",\"version\":1,\"theme\":{}}").unwrap();
        assert!(read(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
