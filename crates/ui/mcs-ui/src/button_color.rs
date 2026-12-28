//! What a button looks like: the app's `primary`, `danger`, … and the color the user gave one
//! (src/shell/buttonColor.ts, ColorPicker.tsx), kept as "#rrggbb" and drawn with black or white
//! text, whichever reads better.

use crate::i18n::Msg;
use crate::{msg, tr};
use egui::{Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::theme::Theme;

/// Reboot Vehicle's until the user gives it another.
pub const REBOOT_COLOR: &str = "#c084fc";

/// The colors MCS's own buttons have, to pick from.
pub const BUTTON_COLORS: [(&str, Msg); 12] = [
    ("#5d8a26", msg!("Green (Execute, Disarm)")),
    ("#1d6b30", msg!("Dark green (Servos Active)")),
    ("#6a2020", msg!("Dark red (Arm)")),
    ("#b42318", msg!("Red (Servos Safed)")),
    ("#e04040", msg!("Bright red (asking to confirm)")),
    ("#6b3a0c", msg!("Brown (fence tools)")),
    ("#ffe14d", msg!("Yellow (Mission)")),
    ("#3ddc84", msg!("Light green (Fence)")),
    (REBOOT_COLOR, msg!("Purple (Reboot Vehicle, Rally)")),
    ("#00e5ff", msg!("Cyan (Overlay)")),
    ("#30343a", msg!("Gray (ordinary buttons)")),
    ("#1a1c1e", msg!("Black (input boxes)")),
];

/// A saved color; None when it isn't one.
pub fn parse(s: &str) -> Option<Color32> {
    let hex = s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// Black or white, whichever has more contrast on `c` (WCAG relative luminance).
pub fn text_on(c: Color32) -> Color32 {
    let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if (lum + 0.05) / 0.05 > 1.05 / (lum + 0.05) {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub fill: Color32,
    pub border: Color32,
    /// The border under the pointer.
    pub hover: Color32,
    pub text: Color32,
    pub strong: bool,
    /// A ring inside: "on", for a button whose color is the user's.
    pub ring: bool,
}

impl Look {
    pub fn plain(t: Theme) -> Self {
        Self {
            fill: t.bg_raised,
            border: t.border,
            hover: t.accent,
            text: t.text,
            strong: false,
            ring: false,
        }
    }

    pub fn active(t: Theme) -> Self {
        Self {
            fill: t.accent_dim,
            border: t.accent,
            ..Self::plain(t)
        }
    }

    pub fn primary(t: Theme) -> Self {
        Self {
            strong: true,
            ..Self::active(t)
        }
    }

    pub fn danger(t: Theme) -> Self {
        Self {
            fill: t.danger_dim,
            border: t.danger,
            strong: true,
            ..Self::plain(t)
        }
    }

    /// Asking to confirm.
    pub fn asking(t: Theme) -> Self {
        Self {
            fill: t.danger,
            border: Color32::from_rgb(0xff, 0x80, 0x80),
            text: Color32::WHITE,
            strong: true,
            ..Self::plain(t)
        }
    }

    /// The safety switch: servos live are green, safed are red, in every theme.
    pub fn servos(t: Theme, live: bool) -> Self {
        let (fill, border) = if live {
            (Color32::from_rgb(0x1d, 0x6b, 0x30), Color32::from_rgb(0x30, 0xd1, 0x58))
        } else {
            (Color32::from_rgb(0xb4, 0x23, 0x18), Color32::from_rgb(0xff, 0x6b, 0x5e))
        };
        Self {
            fill,
            border,
            text: Color32::WHITE,
            strong: true,
            ..Self::plain(t)
        }
    }

    /// The user's color.
    pub fn colored(c: Color32, on: bool) -> Self {
        let text = text_on(c);
        let lighter = |v: u8| (f32::from(v) * 0.65 + 255.0 * 0.35).round() as u8;
        Self {
            fill: c,
            border: Color32::from_rgb(lighter(c.r()), lighter(c.g()), lighter(c.b())),
            hover: text,
            text,
            strong: false,
            ring: on,
        }
    }

    /// For the buttons added to `ui` from here on.
    pub fn apply(self, ui: &mut Ui) {
        let w = &mut ui.visuals_mut().widgets;
        for (v, border) in [
            (&mut w.noninteractive, self.border),
            (&mut w.inactive, self.border),
            (&mut w.hovered, self.hover),
            (&mut w.active, self.hover),
        ] {
            v.weak_bg_fill = self.fill;
            v.bg_fill = self.fill;
            v.bg_stroke = Stroke::new(1.0, border);
            v.fg_stroke = Stroke::new(1.0, self.text);
        }
    }

    pub fn draw_ring(self, ui: &Ui, r: Rect) {
        if self.ring {
            ui.painter().rect_stroke(r, 3.0, Stroke::new(2.0, self.text), StrokeKind::Inside);
        }
    }
}

/// A button's color, None being its default. True when it was changed.
pub fn field(ui: &mut Ui, t: Theme, value: &mut Option<String>, default: Option<&str>) -> bool {
    let before = value.clone();
    ui.horizontal(|ui| {
        ui.label(tr!("Button color"));
        if value.is_none() {
            ui.weak(tr!("color" => "(default)"));
        }
    });
    let shown = value.as_deref().or(default).unwrap_or_default().to_lowercase();
    let (area, _) = ui.allocate_exact_size(vec2(174.0, 62.0), Sense::hover());
    for (i, (color, name)) in BUTTON_COLORS.iter().enumerate() {
        let at = area.min + vec2((i % 6) as f32 * 30.0, 4.0 + (i / 6) as f32 * 30.0);
        let r = Rect::from_min_size(at, vec2(24.0, 24.0));
        let swatch = ui.interact(r, ui.scope_id().with(("swatch", i)), Sense::click()).on_hover_text(name.tr());
        let border = if shown == *color {
            t.text
        } else if swatch.hovered() {
            t.text_muted
        } else {
            t.border
        };
        ui.painter().rect_filled(r, 4.0, parse(color).unwrap_or(t.bg_raised));
        ui.painter().rect_stroke(r, 4.0, Stroke::new(2.0, border), StrokeKind::Inside);
        if swatch.clicked() {
            *value = Some((*color).into());
        }
    }
    ui.allocate_ui_with_layout(vec2(174.0, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.label(tr!("color" => "Custom"));
        let c = parse(&shown).unwrap_or(Color32::from_rgb(0x30, 0x34, 0x3a));
        let mut rgb = [c.r(), c.g(), c.b()];
        if ui.color_edit_button_srgb(&mut rgb).on_hover_text(tr!("Any color")).changed() {
            *value = Some(format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]));
        }
        let r = Rect::from_min_max(pos2(area.right() - 60.0, ui.max_rect().top()), pos2(area.right(), ui.max_rect().bottom()));
        if ui.put(r, egui::Button::new(RichText::new(tr!("color" => "Default")))).clicked() {
            *value = None;
        }
    });
    *value != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_read_and_written_on() {
        assert!(BUTTON_COLORS.iter().all(|(c, _)| parse(c).is_some()));
        assert_eq!(parse("#C084fc"), Some(Color32::from_rgb(0xc0, 0x84, 0xfc)));
        for bad in ["", "#fff", "red", "#12345g", "#é2345", "1234567"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(text_on(parse("#ffe14d").unwrap()), Color32::BLACK);
        assert_eq!(text_on(parse("#6a2020").unwrap()), Color32::WHITE);
    }
}
