//! The app's look (src/core/theme.ts, src/styles.css) for egui: its colors, its font and its
//! shapes. The two built-in themes are the app's (a test compares them); the user may change every
//! color and keep themes of their own, saved as the app saves them.

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::{Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Visuals, vec2};
use serde::{Deserialize, Serialize};

use crate::i18n::Msg;
use crate::{msg, tr};
use mcs_platform::settings::Key;

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const NOTHING: Msg = Msg::as_is("");

/// A color the user can change.
pub struct Var {
    /// The app's name for it, as saved.
    pub key: &'static str,
    pub group: Msg,
    pub label: Msg,
    pub hint: Msg,
    pub of: fn(&mut Theme) -> &mut Color32,
}

macro_rules! theme {
    ($($field:ident, $key:literal, $group:expr, $label:expr, $hint:expr, $dark:literal, $sun:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct Theme {
            pub light: bool,
            pub font_size: f32,
            $(pub $field: Color32,)*
        }

        pub const DEFAULT: Theme = Theme { light: false, font_size: 13.0, $($field: hex($dark),)* };
        /// For a laptop outdoors in bright sun.
        pub const SUNLIGHT: Theme = Theme { light: true, font_size: 14.0, $($field: hex($sun),)* };

        pub static VARS: &[Var] = &[$(Var {
            key: $key,
            group: $group,
            label: $label,
            hint: $hint,
            of: |t| &mut t.$field,
        },)*];
    };
}

#[rustfmt::skip]
theme! {
    bg, "bg", msg!("Backgrounds"), msg!("Window background"), NOTHING, 0x1e2022, 0xd9d9d9;
    bg_panel, "bg-panel", msg!("Backgrounds"), msg!("Panels"), NOTHING, 0x26292c, 0xffffff;
    bg_raised, "bg-raised", msg!("Backgrounds"), msg!("Buttons and controls"), NOTHING, 0x30343a, 0xececec;
    bg_input, "bg-input", msg!("Backgrounds"), msg!("Text boxes"), NOTHING, 0x1a1c1e, 0xffffff;
    bg_bar, "bg-bar", msg!("Backgrounds"), msg!("Tab bars, table headers"), NOTHING, 0x1b1d20, 0xc4c4c4;
    topbar_top, "topbar-top", msg!("Backgrounds"), msg!("Top menu (top)"), NOTHING, 0x2c3034, 0xffffff;
    topbar_bottom, "topbar-bottom", msg!("Backgrounds"), msg!("Top menu (bottom)"), NOTHING, 0x212427, 0xd0d0d0;
    text, "text", msg!("Text and lines"), msg!("Text"), NOTHING, 0xe4e6e8, 0x000000;
    text_muted, "text-muted", msg!("Text and lines"), msg!("Secondary text"), NOTHING, 0x9aa0a6, 0x2a2a2a;
    border, "border", msg!("Text and lines"), msg!("Borders"), NOTHING, 0x3c4148, 0x1a1a1a;
    row_line, "row-line", msg!("Text and lines"), msg!("Row separators"), NOTHING, 0x2c3034, 0x8c8c8c;
    accent, "accent", msg!("Highlights"), msg!("Accent"), msg!("Selected tabs, focused borders, OK / good states"), 0x8cc63f, 0x006b00;
    accent_dim, "accent-dim", msg!("Highlights"), msg!("Accent background"), msg!("Primary and active buttons"), 0x5d8a26, 0x9fe39a;
    danger, "danger", msg!("Highlights"), msg!("Danger"), msg!("Errors, confirm-to-click buttons"), 0xe04040, 0xc00000;
    danger_dim, "danger-dim", msg!("Highlights"), msg!("Danger background"), msg!("Disarm and other danger buttons"), 0x6a2020, 0xffb0b0;
    danger_text, "danger-text", msg!("Highlights"), msg!("Danger text"), msg!("Red text on a control, e.g. a service set to Off"), 0xff8080, 0xc00000;
    warn, "warn", msg!("Highlights"), msg!("Warning"), NOTHING, 0xf0b030, 0x8f5300;
    mcs_accent, "mcs-accent", msg!("Highlights"), msg!("SETTINGS screen"), msg!("Its color, apart from VEHICLE's (the accent)"), 0x5fb0f0, 0x00529b;
    jump, "jump", msg!("Highlights"), msg!("Mission jumps"), msg!("DO_JUMP legs on the Mission Graph"), 0xff9f43, 0xb34d00;
    loiter, "loiter", msg!("Highlights"), msg!("Mission loiters"), msg!("Loiter circles on the Mission Graph"), 0xe879f9, 0xa21caf;
    survey, "survey", msg!("Highlights"), msg!("Survey areas"), msg!("Surveys in the Elements panel, the mission table and on the maps"), 0xff9f43, 0xb34d00;
    los_overlap, "los-overlap", msg!("Highlights"), msg!("Antenna LOS overlap"), msg!("The mission path where two or more ground stations see the vehicle (Antenna LOS, a map in 3D)"), 0x9b5cff, 0x6d28d9;
    chip, "chip", msg!("Highlights"), msg!("Badges"), msg!("Small status badges"), 0x34383e, 0xc8c8c8;
    led_off, "led-off", msg!("Highlights"), msg!("Lights off"), msg!("Indicator lights that are off"), 0x4a4f56, 0x7a7a7a;
    connect_bg, "connect-bg", msg!("Highlights"), msg!("Connect button"), msg!("The CONNECT button (not connected)"), 0x3a2020, 0xffcccc;
    disconnect_bg, "disconnect-bg", msg!("Highlights"), msg!("Disconnect button"), msg!("The DISCONNECT button (connected)"), 0x2b3a1c, 0xc4ecbf;
}

/// A theme with its name, as the app saves and shares it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Named {
    pub name: String,
    pub scheme: String,
    pub font_size: f32,
    /// "#rrggbb" by [`Var::key`].
    pub colors: BTreeMap<String, String>,
}

pub const BUILTIN: [(&str, Theme); 2] = [("MCS Default", DEFAULT), ("High Contrast (Sunlight)", SUNLIGHT)];

pub fn is_builtin(name: &str) -> bool {
    BUILTIN.iter().any(|b| b.0.eq_ignore_ascii_case(name.trim()))
}

/// A theme's name as shown: the built-in ones are saved in English.
pub fn shown_name(name: &str) -> &str {
    match name {
        "MCS Default" => tr!("MCS Default"),
        "High Contrast (Sunlight)" => tr!("High Contrast (Sunlight)"),
        own => own,
    }
}

fn builtin() -> Named {
    Named::new(BUILTIN[0].0, DEFAULT)
}

/// The theme in use, and the user's own ones.
pub const CURRENT: Key<Named> = Key::new("theme.current.v1", builtin);
pub const OWN: Key<Vec<Named>> = Key::new("theme.presets.v1", Vec::new);

pub fn to_hex(c: Color32) -> String {
    let [r, g, b, _] = c.to_array();
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// "#rrggbb", "rrggbb" or "#rgb".
pub fn from_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    let long = match s.len() {
        3 => s.chars().flat_map(|c| [c, c]).collect(),
        6 => s.to_string(),
        _ => return None,
    };
    long.bytes()
        .all(|b| b.is_ascii_hexdigit())
        .then(|| u32::from_str_radix(&long, 16).ok().map(hex))
        .flatten()
}

impl Named {
    pub fn new(name: &str, mut t: Theme) -> Self {
        Self {
            name: name.into(),
            scheme: if t.light { "light" } else { "dark" }.into(),
            font_size: t.font_size,
            colors: VARS.iter().map(|v| (v.key.into(), to_hex(*(v.of)(&mut t)))).collect(),
        }
    }

    /// Missing or bad colors come from the built-in theme of this name, else of this scheme.
    pub fn theme(&self) -> Theme {
        let light = self.scheme == "light";
        let named = BUILTIN.iter().find(|b| b.0 == self.name).map(|b| b.1);
        let mut t = named.unwrap_or(if light { SUNLIGHT } else { DEFAULT });
        t.light = light;
        if (11.0..=18.0).contains(&self.font_size) {
            t.font_size = self.font_size.round();
        }
        for v in VARS {
            if let Some(c) = self.colors.get(v.key).and_then(|c| from_hex(c)) {
                *(v.of)(&mut t) = c;
            }
        }
        t
    }
}

/// Take the saved theme up (the app does at the start of each frame).
pub fn apply_saved(ctx: &Context) {
    let id = egui::Id::unique("theme-named");
    let now = CURRENT.get();
    if ctx.data(|d| d.get_temp::<Named>(id)).as_ref() != Some(&now) {
        apply(ctx, now.theme());
        ctx.data_mut(|d| d.insert_temp(id, now));
        ctx.request_repaint();
    }
}

impl Theme {
    /// Faint highlight of what is pointed at (`--hover`): see-through, over what is there already.
    /// A button's whole background is `button_hover`.
    pub fn hover(&self) -> Color32 {
        if self.light {
            Color32::from_black_alpha(18)
        } else {
            Color32::from_white_alpha(13)
        }
    }

    /// The background of a button pointed at: nothing shows through it.
    pub fn button_hover(&self) -> Color32 {
        self.bg_raised.blend(self.hover())
    }
}

/// The theme in use.
pub fn of(ctx: &Context) -> Theme {
    ctx.data(|d| d.get_temp(egui::Id::unique("theme"))).unwrap_or(DEFAULT)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// The HUD's weight.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Where Linux systems keep DejaVu Sans, which our packages depend on: Debian and Ubuntu, Fedora,
/// openSUSE, Arch.
#[cfg(target_os = "linux")]
const DEJAVU: [&str; 4] = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
];

/// The symbols the app writes as text (✈ ⚙ ▾): on Windows in Segoe UI Symbol, here in DejaVu Sans.
/// What that lacks (⌖ ⏸ 🔒) is in the symbol fonts egui brings on Linux (Cargo.toml). Without
/// DejaVu Sans the app starts all the same, with boxes for a few symbols.
#[cfg(target_os = "linux")]
fn linux_symbols() -> Option<FontData> {
    static TOLD: std::sync::Once = std::sync::Once::new();
    let font = DEJAVU.iter().find_map(|file| std::fs::read(file).ok()).map(FontData::from_owned);
    if font.is_none() {
        TOLD.call_once(|| log::warn!("DejaVu Sans is not installed: some symbols on buttons and tabs show as boxes"));
    }
    font
}

/// The system's font for a language whose signs the UI's own fonts lack, and the font's place in
/// its file. In a page the browser draws them.
fn font_of(language: &str) -> Option<FontData> {
    #[cfg(windows)]
    let files: &[(&str, u32)] = match language {
        "ja" => &[("YuGothM.ttc", 0), ("meiryo.ttc", 0), ("msgothic.ttc", 0)],
        "zh-Hans" => &[("msyh.ttc", 0), ("simsun.ttc", 0)],
        _ => &[],
    };
    // Noto Sans CJK as Debian, Fedora and Arch install it; in the one file Japanese is 0, Simplified
    // Chinese 2. DejaVu Sans has Hebrew.
    #[cfg(not(windows))]
    let files: &[(&str, u32)] = {
        const PLACES: [&str; 3] = [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        ];
        match language {
            "ja" => &PLACES.map(|p| (p, 0)),
            "zh-Hans" => &PLACES.map(|p| (p, 2)),
            _ => &[],
        }
    };
    #[cfg(windows)]
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    #[cfg(not(windows))]
    let dir = std::path::PathBuf::new();
    let read = |(file, index): &(&str, u32)| {
        let mut font = FontData::from_owned(std::fs::read(dir.join(file)).ok()?);
        font.index = *index;
        Some(font)
    };
    let font = files.iter().find_map(read);
    if font.is_none() && !files.is_empty() {
        log::warn!("no font for {language}: its signs show as boxes (on Linux, install Noto Sans CJK)");
    }
    font
}

/// Segoe UI, as the app's `--font`: read from Windows, not bundled. Else egui's own font. With what
/// the language shown needs.
pub fn set_fonts(ctx: &Context) {
    set_fonts_for(ctx, &[crate::i18n::code()]);
}

/// The same with what several languages need: for the list of their names. Reads files.
pub fn set_fonts_for(ctx: &Context, languages: &[&str]) {
    let mut f = FontDefinitions::default();
    let dir = std::env::var_os("WINDIR").map(|d| std::path::PathBuf::from(d).join("Fonts"));
    let mut fallback = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, file) in [
        ("segoe", "segoeui.ttf"),
        ("segoe-bold", "segoeuib.ttf"),
        ("segoe-semibold", "seguisb.ttf"),
        ("symbols", "seguisym.ttf"),
        ("consolas", "consola.ttf"),
    ] {
        if let Some(bytes) = dir.as_ref().and_then(|d| std::fs::read(d.join(file)).ok()) {
            let mut font = FontData::from_owned(bytes);
            if name == "consolas" {
                // It sits higher than Segoe UI beside it.
                font.tweak.y_offset_factor = 0.13;
            }
            f.font_data.insert(name.into(), Arc::new(font));
        }
    }
    let with = |f: &FontDefinitions, name: &str, rest: &[String]| {
        let own = f.font_data.contains_key(name).then(|| name.to_string());
        own.into_iter().chain(rest.iter().cloned()).collect::<Vec<_>>()
    };
    // Before egui's own symbols: the browser takes them from here too.
    fallback = with(&f, "symbols", &fallback);
    // After egui's text font, before its symbols.
    #[cfg(target_os = "linux")]
    if let Some(font) = linux_symbols() {
        f.font_data.insert("symbols".into(), Arc::new(font));
        fallback.insert(1.min(fallback.len()), "symbols".into());
        f.families.entry(FontFamily::Monospace).or_default().push("symbols".into());
    }
    // It has the arrows the others lack; what is still missing (✓ ✎) the browser draws.
    #[cfg(target_arch = "wasm32")]
    fallback.push("Hack".into());
    fallback = with(&f, "segoe", &fallback);
    let strong = with(&f, "segoe-bold", &fallback);
    let semi = with(&f, "segoe-semibold", &fallback);
    f.families.insert(FontFamily::Name("semibold".into()), semi);
    f.families.insert(FontFamily::Proportional, fallback);
    f.families.insert(FontFamily::Name("bold".into()), strong);
    let mono = f.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    // Consolas has no Hebrew.
    let mono = with(&f, "segoe", &mono);
    f.families.insert(FontFamily::Monospace, with(&f, "consolas", &mono));
    for language in languages {
        if let Some(font) = font_of(language) {
            f.font_data.insert((*language).into(), Arc::new(font));
            f.families.values_mut().for_each(|fonts| fonts.push((*language).into()));
        }
    }
    ctx.set_fonts(f);
}

pub fn apply(ctx: &Context, t: Theme) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("theme"), t));
    ctx.set_theme(if t.light { egui::Theme::Light } else { egui::Theme::Dark });
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if t.light {
        egui::SystemTheme::Light
    } else {
        egui::SystemTheme::Dark
    }));
    ctx.all_styles_mut(|s| {
        s.visuals = visuals(t);
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(t.font_size - 2.0)),
            (TextStyle::Body, FontId::proportional(t.font_size)),
            (TextStyle::Button, FontId::proportional(t.font_size)),
            (TextStyle::Heading, bold(t.font_size + 2.0)),
            (TextStyle::Monospace, FontId::monospace(t.font_size - 1.0)),
        ]
        .into();
        s.drag_value_text_style = TextStyle::Body;
        // While something of the plan is dragged each frame is drawn twice on purpose (lib.rs): the
        // lines keep up with it. egui would write a warning over the window.
        #[cfg(debug_assertions)]
        {
            s.debug.consecutive_multipass_warning_cutoff = None;
        }
        s.spacing.item_spacing = vec2(6.0, 4.0);
        s.spacing.button_padding = vec2(8.0, 3.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.menu_margin = Margin::same(4);
    });
}

fn visuals(t: Theme) -> Visuals {
    let mut v = if t.light { Visuals::light() } else { Visuals::dark() };
    let line = |c| Stroke::new(1.0, c);
    v.panel_fill = t.bg_panel;
    v.window_fill = t.bg_panel;
    v.window_stroke = line(t.border);
    v.window_corner_radius = CornerRadius::same(4);
    v.menu_corner_radius = CornerRadius::same(4);
    v.extreme_bg_color = t.bg_input;
    v.text_edit_bg_color = Some(t.bg_input);
    v.faint_bg_color = t.bg_bar;
    v.weak_text_color = Some(t.text_muted);
    v.hyperlink_color = t.accent;
    v.warn_fg_color = t.warn;
    v.error_fg_color = t.danger_text;
    v.selection.bg_fill = t.accent_dim;
    v.selection.stroke = line(t.text);
    v.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(128),
    };
    v.window_shadow = v.popup_shadow;
    let w = &mut v.widgets;
    for (s, fill, border) in [
        (&mut w.noninteractive, t.bg_panel, t.border),
        (&mut w.inactive, t.bg_raised, t.border),
        (&mut w.hovered, t.bg_raised, t.accent),
        (&mut w.active, t.accent_dim, t.accent),
        (&mut w.open, t.bg_raised, t.accent),
    ] {
        s.bg_fill = fill;
        s.weak_bg_fill = fill;
        s.bg_stroke = line(border);
        s.fg_stroke = line(t.text);
        s.corner_radius = CornerRadius::same(3);
        // Buttons never change size.
        s.expansion = 0.0;
    }
    v
}

/// The button for what a form is for.
pub fn primary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let t = of(ui.ctx());
    ui.add(colored(text, t.accent_dim, t.accent))
}

/// A button as the app's `button.primary` or `button.danger`.
pub fn colored(text: &str, fill: Color32, border: Color32) -> egui::Button<'_> {
    let text = egui::RichText::new(text).family(FontFamily::Name("bold".into()));
    egui::Button::new(text).fill(fill).stroke(Stroke::new(1.0, border))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saved and shared themes name their colors by these keys.
    #[test]
    fn keys_of_saved_themes_stay() {
        let keys = "bg bg-panel bg-raised bg-input bg-bar topbar-top topbar-bottom text text-muted border row-line accent accent-dim danger danger-dim \
                    danger-text warn mcs-accent jump loiter survey los-overlap chip led-off connect-bg disconnect-bg";
        assert!(VARS.iter().map(|v| v.key).eq(keys.split_whitespace()));
    }

    #[test]
    fn nothing_shows_through_a_button_pointed_at() {
        for t in [DEFAULT, SUNLIGHT] {
            assert!(t.button_hover().is_opaque() && t.button_hover() != t.bg_raised);
        }
    }

    #[test]
    fn a_theme_comes_back_as_saved() {
        let mut t = SUNLIGHT;
        t.jump = Color32::from_rgb(1, 2, 3);
        assert_eq!(Named::new("Mine", t).theme(), t);
        let mut old = Named::new("Mine", t);
        old.colors.remove("jump");
        old.colors.insert("bg".into(), "red".into());
        assert_eq!(old.theme(), SUNLIGHT, "no gaps in a light theme");
        assert_eq!([from_hex("fff"), from_hex("#12345"), from_hex("é12")], [Some(Color32::WHITE), None, None]);
    }
}
