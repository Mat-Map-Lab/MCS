---
name: mcs-i18n
description: "Use when adding or changing text the user reads, when translating or updating locales/, when adding a language, or when a text shows in the wrong language or order: tr!, msg!, .po files, scripts/i18n.mjs, right-to-left."
---

# Text and translations

English in the code is the text and its key (`crates/ui/mcs-ui/src/i18n/mod.rs`). A text without a
translation shows in English.

**An agent that adds or changes text translates it into every language in the same PR (user
requirement)**, see Catalogs below. Nothing in a PR's CI fails without it; a release doesn't start. People who
contribute needn't.

## In the code
```rust
tr!("Clear")                                    // &'static str
tr!("clear the message list" => "Clear")        // context: one word, several meanings
tr!("Connected: {link}", link)                  // String; or `link = expression`
tr!("{n} waypoint" | "{n} waypoints" % count)   // plural; never build one with "s"
const TITLE: Msg = msg!("Write Params");        // for tables; `.tr()` where it is shown
```
- Whole sentences, not pieces: word order differs. Give single words and button names a context.
- Never keep a `tr!` result in state or a `static`, and never compare it: the language can change.
  Compare ids. Store and look up by the English name.
- Placeholders are checked when it compiles; so are the translations' (`crates/ui/mcs-ui/build/pack.rs`
  leaves out what is wrong, `crates/ui/mcs-ui/tests/languages.rs` names it).
- Spoken: `speech::say_translated(text, english, ..)`: English when Windows has no voice for the language.
- To the system (file dialogs, window titles): `mcs_ui::bidi::unmarked(tr!(..))`.

## Stays in English
- The log and MCS's own lines in Messages. An error both shown and logged:
  `i18n::remember_english()` first on that thread, then log `i18n::english(&error)`.
- Everything made outside `crates/ui/` and `src/` (mission command names, readouts, the ground check,
  the logic catalog): those crates have no UI. Don't add lists that translate them.
- Parameter names, flight modes, STATUSTEXT, units, protocol names, stored names, copied tables.

## Catalogs: `locales/<language>/<crate>/<module>.po`
Once the English is final:
- `node scripts/i18n.mjs`: how many are missing. `--missing <language>`: which.
- `node scripts/i18n.mjs --update <language>`: adds the missing as empty entries and drops the unused.
  Then fill in `msgstr`. Keep `{placeholders}`, line ends and symbols; use the words the catalog
  already uses for a term. A word there with another meaning (OK, a state or a button) needs a context.
- It lists other changes' missing texts too: translate those as well when they are few, else say so.
- `cargo test -p mcs-ui --test languages`; look at the new UI in German (`drive-mcs`).
- Two PRs that both add texts can conflict in a `.po` file: keep both sides' entries, then `--update`.
- Warnings about arming, motors and failsafes: exact before short.
- A release doesn't start while any is missing (`--check` in `.github/workflows/release.yml`).

A new language: its folder, a line in `NAMES` (`crates/ui/mcs-ui/src/i18n/choice.rs`), its plural rule in
`form` and in the script's `FORMS`, and a font if Segoe UI lacks its signs (`font_of` in
`crates/ui/mcs-ui/src/theme.rs`).

## Right to left (Hebrew)
`crates/ui/mcs-ui/src/bidi.rs` puts a mark in front of Hebrew texts and reorders their glyphs after egui
laid them out. The page itself is not mirrored. Text a user types isn't marked.

## Try it
`MCS_LANGUAGE=de` for one run, with `drive-mcs`. Texts get longer: look at narrow panels in German, and
at Hebrew for the order of numbers and Latin words.
