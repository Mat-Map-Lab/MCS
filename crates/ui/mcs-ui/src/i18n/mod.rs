//! The UI in the user's language. English in the code is the message, and what it is looked up by:
//!
//! ```ignore
//! tr!("Clear")                                          // &'static str
//! tr!("clear the message list" => "Clear")              // the same word, another meaning
//! tr!("Connected: {link}", link)                        // String; also `link = expression`
//! tr!("{n} waypoint" | "{n} waypoints" % count)         // by the language's own plural rules
//! msg!("Everything")                                    // for a table; `.tr()` where it is shown
//! ```
//!
//! A text no catalog has is shown in English, so new text needs no entry anywhere: translations are
//! added later, in locales/ (`node scripts/i18n.mjs`).
//!
//! What can be done while MCS compiles is: the macros check the placeholders and find the text's
//! place in the translations, which build.rs packed. Showing it reads that place, no search.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fmt::{Display, Write};
use std::io::Read;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

mod choice;
mod key;
pub use choice::{LANGUAGE, NAMES, SYSTEM, apply_saved};
pub use key::key;

struct Language {
    /// Its folder in locales/.
    code: &'static str,
    /// `pack::Packed::languages` (build/pack.rs), compressed with Brotli.
    packed: &'static [u8],
    /// Its size unpacked.
    size: usize,
}

include!(concat!(env!("OUT_DIR"), "/languages.rs"));

/// The place of a text nobody translated.
pub const NONE: u16 = u16::MAX;

/// Where the text with this key is in the translations: for the macros, while the code compiles.
#[allow(clippy::indexing_slicing)] // `const`: no iterators, and `middle` is below the length
pub const fn place(key: u64) -> u16 {
    let (mut from, mut to) = (0, PLACES.len());
    while from < to {
        let middle = (from + to) / 2;
        let (k, place) = PLACES[middle];
        if k == key {
            return place;
        }
        if k < key {
            from = middle + 1;
        } else {
            to = middle;
        }
    }
    NONE
}

/// Between the plural forms of one text.
const FORMS: char = '\u{1}';

struct Loaded {
    code: &'static str,
    /// All its texts, each ended by a zero.
    texts: String,
    /// Where each begins, by place; and the end of the last.
    starts: Vec<u32>,
}

/// Each language once it was used, kept for good: its texts are handed out as `&'static str`.
static LOADED: [OnceLock<Loaded>; LANGUAGES.len()] = [const { OnceLock::new() }; LANGUAGES.len()];
/// The language's place in `LOADED`, plus one; 0 is English.
static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// Show the UI in this language (its folder's name in locales/); any other name is English.
pub fn set(code: &str) {
    let mut current = 0;
    for (i, (language, slot)) in LANGUAGES.iter().zip(&LOADED).enumerate() {
        if language.code == code {
            slot.get_or_init(|| Loaded::unpack(language));
            current = i + 1;
        }
    }
    CURRENT.store(current, Ordering::Release);
}

/// The language shown: its folder's name in locales/, or "en".
pub fn code() -> &'static str {
    current().map_or("en", |l| l.code)
}

fn current() -> Option<&'static Loaded> {
    // Only this one read in English.
    let i = CURRENT.load(Ordering::Acquire).checked_sub(1)?;
    LOADED.get(i)?.get()
}

impl Loaded {
    fn unpack(language: &Language) -> Self {
        let mut texts = String::with_capacity(language.size);
        if let Err(e) = brotli_decompressor::Decompressor::new(language.packed, 4096).read_to_string(&mut texts) {
            log::error!("the translations into {}: {e}", language.code);
        }
        if crate::bidi::is_rtl(language.code) {
            texts = crate::bidi::mark(&texts);
        }
        Self::new(language.code, texts)
    }

    fn new(code: &'static str, texts: String) -> Self {
        let ends = texts.bytes().zip(1..).filter(|b| b.0 == 0).map(|b| b.1);
        let starts = std::iter::once(0).chain(ends).collect();
        Self { code, texts, starts }
    }

    fn find(&self, place: u16) -> Option<&str> {
        let i = usize::from(place);
        let (from, next) = (*self.starts.get(i)?, *self.starts.get(i + 1)?);
        self.texts.get(from as usize..next as usize - 1).filter(|t| !t.is_empty())
    }

    fn find_form(&self, place: u16, n: u64) -> Option<&str> {
        let forms = self.find(place)?;
        // One form only: a language without plurals, or an unfinished entry.
        forms.split(FORMS).nth(form(self.code, n)).or_else(|| forms.split(FORMS).next_back())
    }
}

/// Which plural form a count takes, as in the catalogs' `msgstr[…]`: Unicode CLDR's categories for
/// whole numbers, in its order (cldr.unicode.org, "Language Plural Rules").
fn form(code: &str, n: u64) -> usize {
    match code {
        "ja" | "zh-Hans" => 0,
        "he" => match n {
            1 => 0,
            2 => 1,
            _ => 2,
        },
        "pt-BR" => usize::from(n > 1),
        "uk" => match (n % 10, n % 100) {
            (1, t) if t != 11 => 0,
            (2..=4, t) if !(12..=14).contains(&t) => 1,
            _ => 2,
        },
        _ => usize::from(n != 1),
    }
}

/// `tr!` of a text without values.
pub fn plain(place: u16, english: &'static str) -> &'static str {
    let Some(text) = current().and_then(|l| l.find(place)) else { return english };
    remember(|| (text.into(), english.into()));
    text
}

/// `tr!` of a text with values.
pub fn fill(place: u16, english: &str, values: &[(&str, &dyn Display)]) -> String {
    let Some(text) = current().and_then(|l| l.find(place)) else {
        return put_in(english, values);
    };
    let text = put_in(text, values);
    remember(|| (text.clone(), put_in(english, values)));
    text
}

/// `tr!` of a text that depends on a count, `{n}`.
pub fn count(place: u16, one: &str, many: &str, n: u64, values: &[(&str, &dyn Display)]) -> String {
    let english = if n == 1 { one } else { many };
    let Some(text) = current().and_then(|l| l.find_form(place, n)) else {
        return put_in(english, values);
    };
    let text = put_in(text, values);
    remember(|| (text.clone(), put_in(english, values)));
    text
}

fn put_in(text: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(text.len() + 16 * values.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((name, after)) = after.split_once('}') else { break };
        if let Some((_, value)) = values.iter().find(|v| v.0 == name) {
            let _ = write!(out, "{value}");
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

thread_local! {
    /// The last texts this thread translated, with their English, once it asked for them.
    static SAID: RefCell<Option<VecDeque<(String, String)>>> = const { RefCell::new(None) };
}

/// For a thread whose errors are both shown and logged: from here on [`english`] knows its texts.
pub fn remember_english() {
    SAID.with(|s| s.borrow_mut().get_or_insert_default().clear());
}

/// A text this thread made, in English, for the log: its readers are not only the user.
pub fn english(text: &str) -> String {
    let mut out = text.to_string();
    // The newest first: it may hold earlier ones as values.
    SAID.with(|s| {
        for (shown, english) in s.borrow().iter().flatten().rev() {
            out = out.replace(shown.as_str(), english);
        }
    });
    out
}

fn remember(both: impl FnOnce() -> (String, String)) {
    SAID.with(|s| {
        if let Some(said) = s.borrow_mut().as_mut() {
            if said.len() >= 32 {
                said.pop_front();
            }
            said.push_back(both());
        }
    });
}

/// A text kept in a table, to be read in the user's language where it is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Msg {
    place: u16,
    english: &'static str,
}

impl Msg {
    /// For `msg!`.
    pub const fn new(place: u16, english: &'static str) -> Self {
        Self { place, english }
    }

    /// For a name no language translates, among others that are.
    pub const fn as_is(name: &'static str) -> Self {
        Self::new(NONE, name)
    }

    pub fn tr(self) -> &'static str {
        plain(self.place, self.english)
    }

    /// For what stays in English: the log, the lines in Messages.
    pub const fn english(self) -> &'static str {
        self.english
    }
}

/// For the macros, when the code compiles: every `{…}` in the text is one of these names, and every
/// name is in the text.
#[allow(clippy::indexing_slicing)] // `const`: no iterators, and every index is below its length
pub const fn fits(text: &str, names: &[&str]) -> bool {
    let t = text.as_bytes();
    let (mut i, mut used) = (0, 0u64);
    while i < t.len() {
        if t[i] == b'}' {
            return false;
        }
        if t[i] == b'{' {
            let from = i + 1;
            while i < t.len() && t[i] != b'}' {
                i += 1;
            }
            let mut n = 0;
            while n < names.len() && (i == t.len() || !same(t, from, i, names[n].as_bytes())) {
                n += 1;
            }
            if n == names.len() {
                return false;
            }
            used |= 1 << n;
        }
        i += 1;
    }
    used.count_ones() as usize == names.len()
}

#[allow(clippy::indexing_slicing)] // as above
const fn same(text: &[u8], from: usize, to: usize, name: &[u8]) -> bool {
    if to - from != name.len() {
        return false;
    }
    let mut i = 0;
    while i < name.len() {
        if text[from + i] != name[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// A text of the UI, in the user's language: see the top of i18n/mod.rs.
#[macro_export]
macro_rules! tr {
    ($text:literal) => { $crate::tr!("" => $text) };
    ($context:literal => $text:literal) => { $crate::msg!($context => $text).tr() };
    ($one:literal | $many:literal % $n:expr $(, $name:ident $(= $value:expr)?)* $(,)?) => {
        $crate::tr!("" => $one | $many % $n $(, $name $(= $value)?)*)
    };
    ($context:literal => $one:literal | $many:literal % $n:expr $(, $name:ident $(= $value:expr)?)* $(,)?) => {{
        const PLACE: u16 = {
            assert!($crate::i18n::fits($many, &["n" $(, stringify!($name))*]), "tr!: the placeholders and the values differ");
            $crate::i18n::place($crate::i18n::key($context, $one))
        };
        let n = $n;
        $crate::i18n::count(PLACE, $one, $many, n as u64, &[("n", &n) $(, (stringify!($name), &$crate::tr_value!($name $(= $value)?)))*])
    }};
    ($text:literal $(, $name:ident $(= $value:expr)?)+ $(,)?) => {
        $crate::tr!("" => $text $(, $name $(= $value)?)+)
    };
    ($context:literal => $text:literal $(, $name:ident $(= $value:expr)?)+ $(,)?) => {{
        const PLACE: u16 = {
            assert!($crate::i18n::fits($text, &[$(stringify!($name)),+]), "tr!: the placeholders and the values differ");
            $crate::i18n::place($crate::i18n::key($context, $text))
        };
        $crate::i18n::fill(PLACE, $text, &[$((stringify!($name), &$crate::tr_value!($name $(= $value)?))),+])
    }};
}

/// A text for a table (a `const` or `static`): see the top of i18n/mod.rs.
#[macro_export]
macro_rules! msg {
    ($text:literal) => { $crate::msg!("" => $text) };
    ($context:literal => $text:literal) => {{
        const MSG: $crate::i18n::Msg = {
            assert!($crate::i18n::fits($text, &[]), "tr!: a placeholder without a value");
            $crate::i18n::Msg::new($crate::i18n::place($crate::i18n::key($context, $text)), $text)
        };
        MSG
    }};
}

/// Part of `tr!`: `name = value`, or a variable of that name.
#[doc(hidden)]
#[macro_export]
macro_rules! tr_value {
    ($name:ident) => {
        $name
    };
    ($name:ident = $value:expr) => {
        $value
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_picks_its_form() {
        let texts = "\0{n} точка\u{1}{n} точки\u{1}{n} точок\0Так\0";
        let uk = Loaded::new("uk", texts.into());
        assert_eq!([0, 2, 3, NONE].map(|p| uk.find(p)), [None, Some("Так"), None, None]);
        assert_eq!(
            [1, 3, 5, 21].map(|n| uk.find_form(1, n)),
            ["{n} точка", "{n} точки", "{n} точок", "{n} точка"].map(Some)
        );
        assert_eq!(uk.find_form(2, 5), Some("Так"));
    }

    // The language is the whole program's: these stay in English, and tests/languages.rs changes it.
    #[test]
    fn english_as_written() {
        let link = "UDP 14550";
        assert_eq!(tr!("Clear"), "Clear");
        assert_eq!(tr!("Lost {link}: {error}", link, error = 5), "Lost UDP 14550: 5");
        assert_eq!(tr!("{n} waypoint" | "{n} waypoints" % 1), "1 waypoint");
        assert_eq!(tr!("{n} waypoint on {link}" | "{n} waypoints on {link}" % 3, link), "3 waypoints on UDP 14550");
        const TABLE: [Msg; 2] = [msg!("Show"), msg!("a flight mode" => "Land")];
        assert_eq!(TABLE.map(Msg::tr), ["Show", "Land"]);
        assert_ne!(key("", "Land"), key("a flight mode", "Land"));
    }

    #[test]
    fn placeholders_match_the_values() {
        assert!(fits("a {b} {c} {b}", &["b", "c"]) && fits("none", &[]));
        for (text, names) in [
            ("{b}", &[][..]),
            ("{b}", &["c"]),
            ("a", &["b"]),
            ("{b", &["b"]),
            ("b}", &["b"]),
            ("{b:.1}", &["b"]),
        ] {
            assert!(!fits(text, names), "{text}");
        }
    }

    #[test]
    fn plural_forms() {
        let forms = |code: &str| [0, 1, 2, 5, 11, 12, 21, 22, 25, 111].map(|n| form(code, n));
        assert_eq!(forms("de"), [1, 0, 1, 1, 1, 1, 1, 1, 1, 1]);
        assert_eq!(forms("he"), [2, 0, 1, 2, 2, 2, 2, 2, 2, 2]);
        assert_eq!(forms("uk"), [2, 0, 1, 2, 2, 2, 0, 1, 2, 2]);
        assert_eq!(forms("ja"), [0; 10]);
    }
}
