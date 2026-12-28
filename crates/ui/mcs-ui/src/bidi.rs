//! Hebrew on screen. egui lays a line out in one direction, guessed from its first letter, so numbers
//! and Latin words in a Hebrew sentence came out backwards and wrapped lines in the wrong order.
//!
//! Every translated line begins with [`MARK`], a Latin letter: egui then lays the line out, and wraps
//! it, left to right in reading order. Before a frame is drawn, [`Plugin`] puts the glyphs of each row
//! where the Unicode Bidirectional Algorithm (UAX #9) wants them, and takes the mark away.

use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::text::{Galley, Glyph, Row};
use egui::epaint::{Mesh, Shape};
use unicode_bidi::{BidiInfo, Level};

/// A letter no text of ours has (a click consonant), narrow, and in the same font as Hebrew.
pub const MARK: char = '\u{1c0}';

/// Whether a language is written from right to left.
pub fn is_rtl(code: &str) -> bool {
    code == "he"
}

/// Texts with their marks: before the first Hebrew letter of each line, and of what follows a symbol,
/// which may be of another font.
pub fn mark(texts: &str) -> String {
    let mut out = String::with_capacity(texts.len() + texts.len() / 8);
    let mut wanted = true;
    for c in texts.chars() {
        if ('\u{590}'..='\u{5ff}').contains(&c) {
            if wanted {
                out.push(MARK);
            }
            wanted = false;
        } else if c.is_control() || (c > '\u{24f}' && !('\u{2010}'..='\u{203a}').contains(&c)) {
            wanted = true;
        }
        out.push(c);
    }
    out
}

/// A text for outside the window (the clipboard, Windows, speech).
pub fn unmarked(text: &str) -> String {
    text.replace(MARK, "")
}

/// Added to the window once: `ctx.add_plugin(bidi::Plugin::default())`.
#[derive(Default)]
pub struct Plugin {
    /// Each text of the last frame, as egui laid it out, and as it is drawn.
    done: HashMap<usize, (Arc<Galley>, Arc<Galley>)>,
}

impl egui::Plugin for Plugin {
    fn debug_name(&self) -> &'static str {
        "right-to-left text"
    }

    fn output_hook(&mut self, _: &egui::Context, output: &mut egui::FullOutput) {
        let mut now = HashMap::new();
        for shape in &mut output.shapes {
            self.shape(&mut shape.shape, &mut now);
        }
        self.done = now;
        for command in &mut output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command
                && text.contains(MARK)
            {
                *text = unmarked(text);
            }
        }
    }
}

impl Plugin {
    fn shape(&self, shape: &mut Shape, now: &mut HashMap<usize, (Arc<Galley>, Arc<Galley>)>) {
        match shape {
            Shape::Vec(all) => all.iter_mut().for_each(|s| self.shape(s, now)),
            Shape::Text(text) if text.galley.job.text.contains(MARK) => {
                let key = Arc::as_ptr(&text.galley) as usize;
                let known = now.get(&key).or_else(|| self.done.get(&key)).cloned();
                // Keeping what egui laid out keeps its address from being used again.
                let both = known.unwrap_or_else(|| (text.galley.clone(), Arc::new(reordered(&text.galley))));
                text.galley = both.1.clone();
                now.insert(key, both);
            }
            _ => {}
        }
    }
}

fn reordered(galley: &Galley) -> Galley {
    let mut out = galley.clone();
    let mut from = 0;
    while from < out.rows.len() {
        let rest = out.rows.get(from..).unwrap_or_default();
        let to = from + rest.iter().position(|r| r.ends_with_newline).map_or(rest.len(), |i| i + 1);
        let rows = out.rows.get_mut(from..to).unwrap_or_default();
        let text: String = rows.iter().flat_map(|r| &r.row.glyphs).map(|g| g.chr).collect();
        if text.contains(MARK) {
            // The mark must not count as the Latin letter it is.
            let text = with_signs(&text.replace(MARK, "\u{2060}"));
            let info = BidiInfo::new(&text, Some(Level::rtl()));
            let levels: Vec<Level> = text.char_indices().filter_map(|(i, _)| info.levels.get(i).copied()).collect();
            let mut at = 0;
            for r in rows {
                let end = at + r.row.glyphs.len();
                row(Arc::make_mut(&mut r.row), levels.get(at..end).unwrap_or_default());
                at = end;
            }
        }
        from = to;
    }
    out
}

/// The text with the sign of each number as one of its digits: UAX #9 puts it behind the number, and
/// "-87.6" would read "87.6-". Only to order the glyphs by; each letter keeps its place in bytes.
fn with_signs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut before, mut rest) = (None, text.chars().peekable());
    while let Some(c) = rest.next() {
        // Not the hyphen of a prefix (ב-57600), a range or a name.
        let is_sign = !before.is_some_and(char::is_alphanumeric) && rest.peek().is_some_and(char::is_ascii_digit);
        out.push(match c {
            '-' | '+' if is_sign => '0',
            '\u{2212}' if is_sign => '\u{ff10}',
            c => c,
        });
        before = Some(c);
    }
    out
}

/// Glyphs that move together: a letter with its points, or the rest of a ligature.
struct Cluster {
    glyphs: std::ops::Range<usize>,
    x: f32,
    width: f32,
    level: Level,
}

fn row(row: &mut Row, levels: &[Level]) {
    let glyphs = &row.glyphs;
    // The space a line was broken at stays at the end, where nobody sees it.
    let shown = glyphs.iter().rposition(|g| !g.chr.is_whitespace()).map_or(0, |i| i + 1);
    let mut all: Vec<Cluster> = Vec::new();
    for (i, (g, level)) in glyphs.iter().zip(levels).enumerate().take(shown) {
        match all.last_mut() {
            Some(last) if g.advance_width == 0.0 => last.glyphs.end = i + 1,
            _ => all.push(Cluster {
                glyphs: i..i + 1,
                x: g.pos.x,
                width: g.advance_width,
                level: *level,
            }),
        }
    }
    let Some(start) = all.first().map(|c| c.x) else { return };
    // With what is between two letters (kerning, letter spacing).
    let nexts: Vec<f32> = all.iter().skip(1).map(|c| c.x).collect();
    for (c, next) in all.iter_mut().zip(nexts) {
        c.width = next - c.x;
    }
    let levels: Vec<Level> = all.iter().map(|c| c.level).collect();
    let mut moves = vec![(0.0, false); glyphs.len()];
    let mut x = start;
    for c in BidiInfo::reorder_visual(&levels).into_iter().filter_map(|i| all.get(i)) {
        let is_mark = glyphs.get(c.glyphs.start).is_some_and(|g| g.chr == MARK);
        for m in moves.get_mut(c.glyphs.clone()).unwrap_or_default() {
            *m = (x - c.x, c.level.is_rtl());
        }
        x += if is_mark { 0.0 } else { c.width };
    }
    let mut vertex = row.visuals.glyph_vertex_range.start;
    for (g, (by, rtl)) in row.glyphs.iter_mut().zip(moves) {
        g.pos.x += by;
        if !g.uv_rect.is_nothing() {
            quad(&mut row.visuals.mesh, vertex, g, by, rtl);
            vertex += 4;
        }
    }
}

/// Move a glyph's four corners; a bracket in Hebrew text is turned around; the mark goes.
fn quad(mesh: &mut Mesh, first: usize, g: &Glyph, by: f32, rtl: bool) {
    let Some([a, b, c, d]) = mesh.vertices.get_mut(first..first + 4) else {
        return;
    };
    if g.chr == MARK {
        (b.pos, c.pos, d.pos) = (a.pos, a.pos, a.pos);
        return;
    }
    for v in [&mut *a, &mut *b, &mut *c, &mut *d] {
        v.pos.x += by;
    }
    if rtl && "()[]{}<>«»‹›".contains(g.chr) {
        std::mem::swap(&mut a.uv, &mut b.uv);
        std::mem::swap(&mut c.uv, &mut d.uv);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is read on screen, from left to right, a line for each row.
    #[cfg(windows)]
    fn drawn(text: &str, width: f32) -> Vec<String> {
        let ctx = egui::Context::default();
        crate::theme::set_fonts(&ctx);
        ctx.add_plugin(Plugin::default());
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = ui.painter().layout(mark(text), egui::FontId::proportional(14.0), egui::Color32::WHITE, width);
            ui.painter().galley(egui::Pos2::ZERO, galley, egui::Color32::WHITE);
        });
        out.textures_delta.clear();
        let mut rows = Vec::new();
        for s in &out.shapes {
            if let Shape::Text(t) = &s.shape {
                for r in &t.galley.rows {
                    let mut glyphs: Vec<_> = r.row.glyphs.iter().filter(|g| g.chr != MARK).collect();
                    glyphs.sort_by(|a, b| a.pos.x.total_cmp(&b.pos.x));
                    rows.push(glyphs.iter().map(|g| g.chr).collect::<String>().trim().to_string());
                }
            }
        }
        rows
    }

    #[cfg(windows)]
    fn backwards(s: &str) -> String {
        s.chars().rev().collect()
    }

    // Segoe UI has both alphabets, so a line is one run: what went wrong. Other fonts differ.
    #[cfg(windows)]
    #[test]
    fn numbers_and_latin_words_read_forwards() {
        assert_eq!(drawn("שלום עולם", 500.0), [backwards("שלום עולם")]);
        let mixed = drawn("מחובר: UDP 127.0.0.1:14550 (פעיל)", 500.0);
        // The brackets keep their characters and are drawn turned around.
        assert_eq!(mixed, [format!("){}( UDP 127.0.0.1:14550 :{}", backwards("פעיל"), backwards("מחובר"))]);
        assert_eq!(drawn("גובה -87.6", 500.0), [format!("-87.6 {}", backwards("גובה"))]);
        assert_eq!(drawn("ב-57600", 500.0), ["57600-ב"]);
        assert_eq!(drawn("MCS מחובר", 500.0), [format!("{} MCS", backwards("מחובר"))]);
    }

    #[cfg(windows)]
    #[test]
    fn a_long_line_wraps_in_reading_order() {
        let rows = drawn("אחת שתיים MCS ארבע חמש שש שבע שמונה", 90.0);
        assert!(rows.len() > 1, "{rows:?}");
        assert!(rows[0].ends_with(&backwards("אחת")), "{rows:?}");
        assert!(rows[rows.len() - 1].starts_with(&backwards("שמונה")), "{rows:?}");
    }

    #[test]
    fn marks_come_and_go() {
        assert_eq!(mark("Clear"), "Clear");
        assert_eq!(unmarked(&mark("▲ שלום\nעולם")), "▲ שלום\nעולם");
        assert_eq!(mark("א\0ב").matches(MARK).count(), 2);
    }
}
