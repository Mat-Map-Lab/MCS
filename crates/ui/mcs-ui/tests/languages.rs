//! Translations from their .po files to what is shown. The language is the whole program's, so only
//! one test here changes it, in a program of its own.

#[path = "../src/i18n/key.rs"]
mod key;
#[path = "../build/pack.rs"]
mod pack;

use mcs_ui::{i18n, tr};

const UK: &str = r##"
msgid ""
msgstr "Language: uk\n"

#: a comment
msgctxt "clear the message list"
msgid "Clear"
msgstr "Очистити"

msgid "Lost {link}: {error}"
msgstr "{error} "
"({link})"

msgid "{n} waypoint"
msgid_plural "{n} waypoints"
msgstr[0] "{n} точка"
msgstr[1] "{n} точки"
msgstr[2] "{n} точок"

msgid "Bad {link}"
msgstr "Погано {ссилка}"

#, fuzzy
msgid "Unsure"
msgstr "Непевно"

msgid "Later"
msgstr ""
"##;

#[test]
fn reading_the_files() {
    let dir = std::env::temp_dir().join(format!("mcs-languages-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("uk/area")).unwrap();
    std::fs::write(dir.join("uk/area/a.po"), UK).unwrap();
    let packed = pack::pack(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    let packed = packed.unwrap();
    // Without a mistake in the catalog (it warns), one to be looked at, and one not done.
    assert_eq!(packed.warnings.len(), 1, "{:?}", packed.warnings);
    let keys = [("clear the message list", "Clear"), ("", "Lost {link}: {error}"), ("", "{n} waypoint")];
    assert_eq!(packed.keys, keys.map(|(context, id)| key::key(context, id)));
    let texts = "Очистити\0{error} ({link})\0{n} точка\u{1}{n} точки\u{1}{n} точок\0";
    assert_eq!(packed.languages, [("uk".to_string(), texts.to_string())]);
}

#[test]
fn our_catalogs_are_sound() {
    let packed = pack::pack(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../locales").as_ref()).unwrap();
    assert!(packed.warnings.is_empty(), "{:#?}", packed.warnings);
}

#[test]
fn shown_in_the_language_chosen() {
    let clear = || tr!("clear the message list" => "Clear");
    assert_eq!(clear(), "Clear");
    i18n::set("de");
    assert_eq!((clear(), tr!("Clear"), tr!("No messages.")), ("Leeren", "Clear", "Keine Meldungen."));
    // For the log.
    i18n::remember_english();
    let shown = format!("firmware: {}", tr!("No messages."));
    assert_eq!(
        (shown.as_str(), i18n::english(&shown).as_str()),
        ("firmware: Keine Meldungen.", "firmware: No messages.")
    );
    i18n::set("he");
    assert_eq!(mcs_ui::bidi::unmarked(clear()), "ניקוי");
    i18n::set("no such language");
    assert_eq!(clear(), "Clear");
}
