//! SETTINGS > General > Map and terrain data (src/system/SystemSettings.tsx DataFolderSection,
//! TerrainSourceSetting.tsx, TerrainMemorySetting.tsx, TerrainRadiusSetting.tsx).

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use eframe::egui::{Button, ComboBox, Key as K, RichText, Slider, TextEdit, Ui};
use mcs_map::terrain_heatmap::{MAX_RADIUS_3D_M, MIN_RADIUS_3D_M, RADIUS_3D_M};
use mcs_map::terrain_source::TerrainDataset;
use mcs_vehicle::readouts::Quantity;

use super::general::row;
use crate::connection::away;
use crate::data_dir::{self, DEFAULT_MB, FOLDER, Folder, MEMORY, MEMORY_MB, RADIUS_3D, Source, TERRAIN};
use crate::platform;
use crate::setup_screen::{Level, check, choice, note, section, status};
use crate::{theme, units};

/// The app's names for the cache's folders.
const LAYERS: [(&str, Msg); 10] = [
    ("EoxS2Cloudless", msg!("Sentinel-2 satellite")),
    ("UsgsImagery", msg!("USGS imagery")),
    ("UsgsTopo", msg!("USGS Topo")),
    ("OpenStreetMap", msg!("OpenStreetMap")),
    ("GoogleSatelliteMap", msg!("Google Satellite")),
    ("GoogleHybridMap", msg!("Google Hybrid labels")),
    ("GoogleMap", msg!("Google Map")),
    ("BingSatelliteMap", msg!("Bing Satellite")),
    ("BingHybridMap", msg!("Bing Hybrid")),
    ("FaaVfrSectional", msg!("FAA VFR Sectional")),
];

fn layer_name(folder: &str) -> String {
    LAYERS.iter().find(|l| l.0 == folder).map_or(folder, |l| l.1.tr()).into()
}

#[derive(Default)]
pub struct MapData {
    /// What is typed of the custom folder.
    draft: Option<String>,
    picking: Option<Receiver<Option<PathBuf>>>,
    looked: bool,
}

fn sub(ui: &mut Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(title).font(theme::bold(theme::of(ui.ctx()).font_size)));
    ui.add_space(2.0);
}

impl MapData {
    pub fn ui(&mut self, ui: &mut Ui) {
        section(ui, tr!("Map and terrain data"), |ui| {
            // A page has no data folder and reads one terrain, in small tiles.
            if !platform::DESKTOP {
                return radius(ui);
            }
            note(
                ui,
                tr!(
                    "Where map tiles and terrain heights are read from, and where map tiles downloaded while Online are saved. A custom folder must be laid out like Mission Planner's, as MPDataFetcher packages it: gmapcache\\TileDBv3\\… for map tiles and srtm\\*.hgt for terrain (MCS keeps the AWS Terrain Tiles in terrarium\\ beside them)."
                ),
            );
            ui.add_space(6.0);
            self.folder(ui);
            terrain(ui);
            memory(ui);
            radius(ui);
        });
    }

    fn choose(&mut self, ui: &Ui, f: &Folder) {
        self.draft = None;
        FOLDER.set(f);
        data_dir::look(ui.ctx());
    }

    fn folder(&mut self, ui: &mut Ui) {
        if !std::mem::replace(&mut self.looked, true) {
            data_dir::look(ui.ctx());
        }
        let mut f = FOLDER.get();
        let info = data_dir::info();
        let default = info.as_ref().map_or_else(String::new, |i| format!("{}\n", i.default_dir.display()));
        let about = format!(
            "{default}{}",
            if cfg!(windows) {
                tr!("Chosen when MCS was installed; otherwise Mission Planner's folder if it is installed, else %ProgramData%\\MCS.")
            } else {
                tr!("In MCS's own folder.")
            }
        );
        if choice(ui, f.source == Source::MissionPlanner, tr!("Default folder"), &about) {
            f.source = Source::MissionPlanner;
            self.choose(ui, &f);
        }
        if choice(ui, f.source == Source::Custom, tr!("Custom folder"), "") {
            f.source = Source::Custom;
            self.choose(ui, &f);
        }
        if let Some(Ok(dir)) = self.picking.as_ref().map(Receiver::try_recv) {
            self.picking = None;
            if let Some(dir) = dir {
                (f.source, f.custom) = (Source::Custom, dir.display().to_string());
                self.choose(ui, &f);
            }
        }
        ui.add_enabled_ui(f.source == Source::Custom, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                let mut text = self.draft.clone().unwrap_or_else(|| f.custom.clone());
                let r = ui.add(
                    TextEdit::singleline(&mut text)
                        .desired_width(480.0)
                        .hint_text(tr!("Folder that holds gmapcache and srtm")),
                );
                if r.changed() {
                    self.draft = Some(text.clone());
                }
                if r.lost_focus() {
                    let typed = self.draft.take().map(|d| d.trim().to_string());
                    if let Some(d) = typed.filter(|d| *d != f.custom && !ui.input(|i| i.key_pressed(K::Escape))) {
                        f.custom = d;
                        self.choose(ui, &f);
                    }
                }
                if ui.add_enabled(self.picking.is_none(), Button::new(tr!("Browse…"))).clicked() {
                    let at = f.chosen().or_else(|| info.as_ref().map(|i| i.default_dir.clone()));
                    self.picking = Some(away(ui.ctx(), move || {
                        let d = crate::platform::FileDialog::new();
                        at.map_or(d.clone(), |at| d.set_directory(at)).pick_folder()
                    }));
                }
            });
        });
        ui.add_space(4.0);
        let Some(info) = info else {
            note(ui, tr!("Checking the folder…"));
            return;
        };
        for (ok, text) in data_dir::report(&info, &f, layer_name) {
            status(ui, if ok { Level::Ok } else { Level::Warn }, &text);
        }
    }
}

fn terrain(ui: &mut Ui) {
    let mut s = TERRAIN.get();
    let old = s;
    sub(ui, tr!("Terrain heights"));
    note(
        ui,
        tr!("Where the ground heights come from: the Ground readout, mission ground checks, the terrain the vehicle asks for and the simulator's home."),
    );
    ui.add_space(6.0);
    let name = |d| match d {
        TerrainDataset::Srtm => "SRTM (ArduPilot)",
        TerrainDataset::TerrainTiles => "Terrain Tiles (AWS)",
    };
    let srtm = tr!(
        "1° squares from terrain.ardupilot.org, as Mission Planner uses (kept in {folder}). A radar surface: buildings and trees are in it.",
        folder = "srtm\\"
    );
    let tiles = tr!(
        "Mapzen's Terrain Tiles on AWS Open Data (kept in {folder}): SRTM mixed with national elevation models, bare ground in places such as the US (~10 m there).",
        folder = "terrarium\\"
    );
    for (d, about) in [(TerrainDataset::Srtm, srtm), (TerrainDataset::TerrainTiles, tiles)] {
        if choice(ui, s.dataset == d, name(d), &about) {
            s.dataset = d;
        }
    }
    note(
        ui,
        &tr!(
            "Where {chosen} has no data, use {other} for:",
            chosen = name(s.dataset),
            other = name(s.dataset.other())
        ),
    );
    ui.add_space(4.0);
    let f = &mut s.fill_gaps;
    check(ui, &mut f.maps, tr!("Maps"), tr!("The Ground readout under the mouse and the 3D view"));
    check(ui, &mut f.mission, tr!("Mission checks"), tr!("Ground heights for the mission, home altitude"));
    let vehicle = tr!("Heights sent to the autopilot's terrain database (terrain following)");
    check(ui, &mut f.vehicle, tr!("Vehicle terrain data"), vehicle);
    check(ui, &mut f.sitl, tr!("Simulator home"), tr!("The ground height the simulator starts at"));
    if s != old {
        TERRAIN.set(&s);
        data_dir::change_terrain(ui.ctx());
    }
}

fn memory(ui: &mut Ui) {
    sub(ui, tr!("Terrain memory"));
    let now = MEMORY.get();
    let name = |mb| if mb == DEFAULT_MB { tr!("{mb} MB (default)", mb) } else { format!("{mb} MB") };
    let about = tr!(
        "Each 1° square takes up to 25 MB. Over the limit, the least recently used are dropped and read from the data folder again when needed. Raise it if missions or flights cross many squares."
    );
    let control = |ui: &mut Ui| {
        ComboBox::from_id_salt("terrain-memory")
            .width(160.0)
            .selected_text(name(now))
            .show_ui(ui, |ui| {
                for mb in MEMORY_MB {
                    if ui.selectable_label(mb == now, name(mb)).clicked() {
                        MEMORY.set(&mb);
                        data_dir::change_terrain(ui.ctx());
                    }
                }
            });
    };
    row(ui, tr!("SRTM squares kept in memory"), about, control, "");
}

/// The radius is tens of km: in the long unit beside the chosen distance unit.
fn long_unit(u: &units::Units) -> (&'static str, f64) {
    match u.label(Quantity::Dist) {
        "ft" | "mi" => ("mi", 1609.344),
        "nm" => ("nm", 1852.0),
        _ => ("km", 1000.0),
    }
}

fn radius(ui: &mut Ui) {
    let (label, m) = long_unit(&units::of(ui.ctx()));
    let shown = |r: f64| format!("{} {label}", units::trimmed(r / m, 1));
    sub(ui, tr!("3D terrain radius"));
    note(
        ui,
        &tr!(
            "How far around the vehicle (or home) the 3D views show terrain, from {min} to {max}; beyond it the ground is flat. A larger radius reads and, while Online, downloads more terrain, and takes longer to fill in.",
            min = shown(MIN_RADIUS_3D_M),
            max = shown(MAX_RADIUS_3D_M)
        ),
    );
    let control = |ui: &mut Ui| {
        let mut r = data_dir::radius_3d() / m;
        let slider = Slider::new(&mut r, MIN_RADIUS_3D_M / m..=MAX_RADIUS_3D_M / m);
        if ui.add(slider.suffix(format!(" {label}")).max_decimals(1)).changed() {
            // Whole 100 m, as in the app.
            RADIUS_3D.set(&(r * m / 100.0).round().mul_add(100.0, 0.0).clamp(MIN_RADIUS_3D_M, MAX_RADIUS_3D_M));
        }
        let b = Button::new(tr!("Default ({fallback})", fallback = shown(RADIUS_3D_M)));
        let b = ui.add_enabled(data_dir::radius_3d() != RADIUS_3D_M, b);
        if b.on_hover_text(tr!("Back to the default radius")).clicked() {
            RADIUS_3D.reset();
        }
    };
    row(ui, tr!("3D Flight Map"), tr!("The 3D view of every Map tab (its 3D button)"), control, "");
}
