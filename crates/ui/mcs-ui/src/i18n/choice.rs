//! Which language the user chose: SETTINGS > General > Language.

use mcs_platform::settings::Key;

/// Each in itself: who can't read the language shown still finds theirs. By folder in locales/.
pub const NAMES: [(&str, &str); 8] = [
    ("en", "English"),
    ("es", "Español"),
    ("he", "עברית"),
    ("zh-Hans", "简体中文"),
    ("pt-BR", "Português (Brasil)"),
    ("uk", "Українська"),
    ("ja", "日本語"),
    ("de", "Deutsch"),
];

/// The first of the system's languages that MCS has.
pub const SYSTEM: &str = "system";

/// One of `NAMES`, or `SYSTEM`. Not in profiles: it is the person's, not the setup's.
pub const LANGUAGE: Key<String> = Key::new("ui.language.v1", || "en".into());

/// Show the UI in the language chosen (`MCS_LANGUAGE` for one run).
pub fn apply_saved() {
    let chosen = std::env::var("MCS_LANGUAGE").unwrap_or_else(|_| LANGUAGE.get());
    super::set(if chosen == SYSTEM { first_of(&mcs_platform::languages()) } else { &chosen });
}

fn first_of(preferred: &[String]) -> &'static str {
    preferred.iter().find_map(|tag| offered(tag)).unwrap_or("en")
}

/// Any Portuguese is Brazilian, any Chinese not said to be Traditional is Simplified; "iw" is
/// Hebrew's old code.
fn offered(tag: &str) -> Option<&'static str> {
    let tag = tag.to_ascii_lowercase();
    let mut parts = tag.split(['-', '.', '@']);
    let wanted = match parts.next()? {
        "zh" if parts.any(|p| ["hant", "tw", "hk", "mo"].contains(&p)) => return None,
        "zh" => "zh-Hans",
        "iw" => "he",
        "pt" => "pt-BR",
        other => return NAMES.iter().map(|n| n.0).find(|n| *n == other),
    };
    Some(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_systems_language() {
        let first = |tags: &[&str]| first_of(&tags.iter().map(ToString::to_string).collect::<Vec<_>>());
        assert_eq!(first(&["de-AT"]), "de");
        assert_eq!(first(&["pt-PT"]), "pt-BR");
        assert_eq!(first(&["zh-CN.UTF-8"]), "zh-Hans");
        assert_eq!(first(&["zh-Hant-HK", "ja-JP"]), "ja");
        assert_eq!(first(&["iw"]), "he");
        assert_eq!(first(&["fr-FR", "en-US", "de"]), "en");
        assert_eq!(first(&["C.UTF-8"]), "en");
        assert_eq!(first(&[]), "en");
    }

    /// Each language offered has its translations, and the other way round.
    #[test]
    fn all_are_offered() {
        let mut named: Vec<_> = NAMES.iter().map(|n| n.0).filter(|n| *n != "en").collect();
        let mut packed: Vec<_> = super::super::LANGUAGES.iter().map(|l| l.code).collect();
        named.sort_unstable();
        packed.sort_unstable();
        assert_eq!(named, packed);
    }
}
