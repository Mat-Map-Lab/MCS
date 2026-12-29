//! Fuzzy search of the log's fields (src/core/fuzzy.ts, src/logReview/fieldSearch.ts). Each word
//! typed matches when its letters appear in order in a field's name, its full id ("gpsalt" finds
//! GPS[0].Alt), its unit or its documentation; letters together, at the start of a word or a
//! capital score more, gaps less. A word with a typo ("airsped") or one that means the same
//! ("altitude" for Alt) matches too. Every word must match.

use mcs_dataflash::log::ReviewMessage;
use mcs_param_docs::log_meta::LogDocs;

/// Words that mean the same in log names and docs: ArduPilot's abbreviations and the words for
/// them.
const SYNONYMS: &[&[&str]] = &[
    &["airspeed", "as", "aspd", "arsp", "tas", "eas"],
    &["alt", "altitude", "height", "agl", "msl", "amsl"],
    &["climb", "crt", "climbrate", "vz", "vertical", "sink"],
    &["spd", "speed", "velocity", "vel", "gspd", "groundspeed"],
    &["hdg", "heading", "yaw", "course", "gcrs"],
    &["roll", "bank"],
    &["pitch", "nose"],
    &["batt", "battery", "bat"],
    &["volt", "voltage", "volts", "vcc"],
    &["curr", "current", "amps"],
    &["mah", "consumed", "curtot", "capacity"],
    &["energy", "wh", "enrgtot"],
    &["thr", "throttle", "thrust", "thrin", "throut", "tho"],
    &["temp", "temperature"],
    &["rc", "radio", "rcin", "stick"],
    &["rssi", "signal", "link"],
    &["servo", "pwm", "rcou", "output"],
    &["lat", "latitude"],
    &["lng", "lon", "longitude"],
    &["vibe", "vibration", "vib", "clip"],
    &["accel", "acceleration", "acc"],
    &["gyro", "rotation", "rate"],
    &["mag", "compass", "magnetometer"],
    &["baro", "barometer", "pressure", "press"],
    &["gps", "gnss"],
    &["sats", "satellites", "nsats", "numsats"],
    &["hdop", "vdop", "dop", "precision"],
    &["ekf", "nkf", "xkf", "estimate", "estimator", "innovation"],
    &["rpm", "esc", "motor"],
    &["elev", "elevator"],
    &["ail", "aileron"],
    &["rudd", "rudder"],
    &["flap", "flaps"],
    &["des", "desired", "target", "demanded"],
    &["err", "error"],
    &["wind", "vwn", "vwe", "wn", "we"],
    &["dist", "distance", "range", "rngfnd", "rfnd", "lidar"],
    &["terr", "terrain"],
    &["att", "attitude", "ahrs"],
    &["wp", "waypoint", "wpdist", "nav", "navigation"],
    &["mem", "memory", "freemem"],
    &["cpu", "load", "perf"],
    &["pos", "position"],
];

const MATCH: i32 = 16;
const BOUNDARY: i32 = 8;
const FIRST_CHAR: i32 = 10;
const CAMEL: i32 = 7;
const CONSECUTIVE: i32 = 4;
const GAP_START: i32 = 2;
/// Can't be.
const NONE: i32 = i32::MIN / 2;

/// What the letter `c` is worth after `p`.
fn bonus(p: Option<u8>, c: u8) -> i32 {
    let Some(p) = p else { return FIRST_CHAR };
    if !p.is_ascii_alphanumeric() {
        BOUNDARY
    } else if p.is_ascii_lowercase() && c.is_ascii_uppercase() {
        CAMEL
    } else if p.is_ascii_digit() != c.is_ascii_digit() {
        CAMEL - 1
    } else {
        0
    }
}

/// How well `p` (lower case) matches `s`, 0 to 1 (0: its letters aren't all there in order).
fn fuzzy(p: &str, s: &str) -> f64 {
    let (p, s) = (p.as_bytes(), s.as_bytes());
    let (n, m) = (p.len(), s.len());
    // Most texts don't have the letters: told quickly.
    let mut rest = s.iter();
    if n == 0 || n > m || !p.iter().all(|c| rest.any(|x| x.to_ascii_lowercase() == *c)) {
        return 0.0;
    }
    // before[j]: the best score with the letter before matched at s[j].
    let (mut before, mut now) = (vec![NONE; m], vec![NONE; m]);
    for (i, letter) in p.iter().enumerate() {
        now.fill(NONE);
        // Best of before[k] + k over k <= j - 2 (a gap before j costs GAP_START and its length).
        let mut run = NONE;
        // before[j - 2], before[j - 1] and s[j - 1].
        let (mut two_back, mut back, mut last) = (NONE, NONE, None);
        for (j, (c, (old, new))) in (0..).zip(s.iter().zip(before.iter().zip(&mut now))) {
            run = run.max(two_back + j - 2);
            let together = back + CONSECUTIVE;
            (two_back, back) = (back, *old);
            let p = last.replace(*c);
            if c.to_ascii_lowercase() != *letter {
                continue;
            }
            let here = MATCH + bonus(p, *c);
            if i == 0 {
                *new = here;
                continue;
            }
            let best = together.max(run - j - GAP_START + 1);
            if best > NONE / 2 {
                *new = best + here;
            }
        }
        std::mem::swap(&mut before, &mut now);
    }
    let raw = before.into_iter().max().unwrap_or(NONE);
    if raw <= NONE / 2 {
        return 0.0;
    }
    // Out of the best a word this long could score (all together, starting a word).
    let most = n as i32 * MATCH + FIRST_CHAR + (n as i32 - 1) * (BOUNDARY + CONSECUTIVE);
    (f64::from(raw) / f64::from(most)).clamp(0.01, 1.0)
}

/// Is `a` made into `b` by at most `most` edits (insert, delete, change, swap two)?
fn like(a: &str, b: &str, most: usize) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len().abs_diff(b.len()) > most {
        return false;
    }
    let mut two_before: Vec<usize> = Vec::new();
    let mut before: Vec<usize> = (0..=b.len()).collect();
    let mut last_x = None;
    for (i, x) in (1..).zip(a) {
        let mut now = Vec::with_capacity(before.len());
        now.push(i);
        let mut left = i;
        // The letter of `b` before this one, and the edits up to before it two rows up.
        let mut older = two_before.iter();
        let mut swap: Option<(&u8, usize)> = None;
        for (y, (diagonal, up)) in b.iter().zip(before.iter().zip(before.iter().skip(1))) {
            let change = usize::from(x != y);
            left = (up + 1).min(left + 1).min(diagonal + change);
            if let Some((_, edits)) = swap.filter(|s| x == s.0 && last_x == Some(y)) {
                left = left.min(edits + 1);
            }
            swap = older.next().map(|edits| (y, *edits));
            now.push(left);
        }
        if now.iter().skip(1).all(|d| *d > most) {
            return false;
        }
        last_x = Some(x);
        two_before = std::mem::replace(&mut before, now);
    }
    before.last().is_some_and(|d| *d <= most)
}

fn typos(letters: usize) -> usize {
    match letters {
        8.. => 2,
        4..=7 => 1,
        _ => 0,
    }
}

fn words(s: &str) -> Vec<String> {
    let all = s.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty());
    all.map(str::to_ascii_lowercase).collect()
}

/// A field's texts to match.
struct Haystack<'a> {
    name: &'a str,
    /// With what it belongs to ("GPS[0].Alt").
    id: String,
    unit: &'a str,
    /// What it is.
    doc: &'a str,
    doc_words: Vec<String>,
}

// How much each place counts, and the least a fuzzy match there must score (documentation is
// long: a scattered match there is noise).
const IN_NAME: f64 = 100.0;
const IN_ID: f64 = 90.0;
const IN_UNIT: f64 = 40.0;
const IN_DOC: f64 = 60.0;
const IN_MSG_DOC: f64 = 30.0;
const DOC_MIN: f64 = 0.5;
const TYPO: f64 = 35.0;
const SYNONYM: f64 = 0.8;
/// Matches kept: those scoring at least this share of the best one.
const KEEP: f64 = 0.35;

fn in_doc(word: &str, doc: &str) -> f64 {
    let f = if word.len() < 3 { 0.0 } else { fuzzy(word, doc) };
    if f >= DOC_MIN { f } else { 0.0 }
}

/// A like word: only as a whole name or word, or a name's start (a short abbreviation matched
/// fuzzily would match nearly everything).
fn synonym_score(w: &str, h: &Haystack<'_>) -> (f64, bool) {
    let starts = h.name.get(..w.len()).is_some_and(|s| s.eq_ignore_ascii_case(w));
    if h.name.eq_ignore_ascii_case(w) {
        (IN_NAME, false)
    } else if words(&h.id).iter().any(|x| x == w) {
        (IN_ID, false)
    } else if w.len() >= 3 && starts {
        (0.8 * IN_NAME, false)
    } else if w.len() >= 3 && h.doc_words.iter().any(|x| x == w) {
        (IN_DOC, true)
    } else {
        (0.0, false)
    }
}

/// One word against a field: its best match, and whether that was in the documentation. `about`:
/// how well the word matches what the message is.
fn term_score(w: &str, about: f64, h: &Haystack<'_>) -> (f64, bool) {
    let by_name = (IN_NAME * fuzzy(w, h.name)).max(IN_ID * fuzzy(w, &h.id)).max(IN_UNIT * fuzzy(w, h.unit));
    let mut by_doc = (IN_DOC * in_doc(w, h.doc)).max(IN_MSG_DOC * about);
    let edits = typos(w.len());
    let typo = edits > 0 && by_name == 0.0;
    if typo && by_doc == 0.0 && h.doc_words.iter().any(|x| x.len() >= 4 && like(w, x, edits)) {
        by_doc = TYPO;
    }
    let by_name = if typo && like(w, &h.name.to_ascii_lowercase(), edits) {
        TYPO
    } else {
        by_name
    };
    let mut best = if by_name >= by_doc { (by_name, false) } else { (by_doc, true) };
    for group in SYNONYMS.iter().filter(|g| g.contains(&w)) {
        for s in group.iter().filter(|s| **s != w) {
            let (score, doc) = synonym_score(s, h);
            if score * SYNONYM > best.0 {
                best = (score * SYNONYM, doc);
            }
        }
    }
    best
}

/// A field found.
#[derive(Debug, PartialEq)]
pub struct FieldHit {
    /// Index among the message's.
    pub field: usize,
    /// Its documentation was why (shown under it then).
    pub by_doc: bool,
    score: f64,
}

#[derive(Debug, PartialEq)]
pub struct MessageHit {
    /// Index among the log's.
    pub message: usize,
    pub fields: Vec<FieldHit>,
    score: f64,
}

/// The messages and fields that match `query`, the best first (all of them, in order, for none).
pub fn search(messages: &[ReviewMessage], docs: Option<&LogDocs>, query: &str) -> Vec<MessageHit> {
    let query = query.to_lowercase();
    let terms: Vec<&str> = query.split_whitespace().collect();
    let mut out: Vec<MessageHit> = Vec::new();
    for (message, m) in messages.iter().enumerate().filter(|(_, m)| !m.fields.is_empty()) {
        let doc = docs.and_then(|d| d.messages.get(&m.kind));
        // The same for each of its fields.
        let about: Vec<f64> = terms.iter().map(|w| doc.map_or(0.0, |d| in_doc(w, &d.description))).collect();
        let found = m.fields.iter().enumerate().filter_map(|(field, f)| {
            let what = doc.and_then(|d| d.fields.get(&f.name)).map_or("", String::as_str);
            let h = Haystack {
                name: &f.name,
                id: if terms.is_empty() { String::new() } else { format!("{}.{}", m.name, f.name) },
                unit: f.unit.as_deref().unwrap_or(""),
                doc: what,
                doc_words: if terms.is_empty() { Vec::new() } else { words(what) },
            };
            let (mut score, mut by_doc) = (0.0, false);
            for (w, about) in terms.iter().zip(&about) {
                let one = term_score(w, *about, &h);
                if one.0 == 0.0 {
                    return None;
                }
                score += one.0;
                by_doc |= one.1;
            }
            Some(FieldHit { field, by_doc, score })
        });
        let fields: Vec<_> = found.collect();
        if !fields.is_empty() {
            let score = fields.iter().map(|f| f.score).fold(0.0, f64::max);
            out.push(MessageHit { message, fields, score });
        }
    }
    let cut = KEEP * out.iter().map(|h| h.score).fold(0.0, f64::max);
    out.retain(|h| h.score >= cut);
    for h in &mut out {
        h.fields.retain(|f| f.score >= cut);
    }
    // Equal ones stay as the log lists them.
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out
}

/// The tests of src/logReview/fieldSearch.test.ts.
#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use mcs_dataflash::log::ReviewField;
    use mcs_param_docs::log_meta::LogMessageDoc;

    use super::*;

    fn message(name: &str, kind: &str, fields: &[(&str, &str)]) -> ReviewMessage {
        let field = |(name, unit): &(&str, &str)| ReviewField {
            name: (*name).into(),
            unit: (!unit.is_empty()).then(|| (*unit).into()),
        };
        ReviewMessage {
            name: name.into(),
            kind: kind.into(),
            instance: None,
            count: 10,
            fields: fields.iter().map(field).collect(),
        }
    }

    fn messages() -> Vec<ReviewMessage> {
        vec![
            message("AETR", "AETR", &[("Ail", ""), ("Elev", ""), ("Thr", "")]),
            message("AHR2", "AHR2", &[("Roll", "deg"), ("Alt", "m"), ("Lat", "deglatitude")]),
            message("CTUN", "CTUN", &[("NavRoll", "deg"), ("As", "m/s")]),
            message("GPS[0]", "GPS", &[("Alt", "m"), ("Spd", "m/s")]),
        ]
    }

    fn docs() -> LogDocs {
        let doc = |description: &str, fields: &[(&str, &str)]| LogMessageDoc {
            description: description.into(),
            fields: fields.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect(),
        };
        let control = "Normalised pre-mixer control surface outputs";
        let elevator = "Pre-mixer value for elevator output (between -4500 and 4500)";
        let airspeed = "Airspeed estimate (or measurement if airspeed sensor healthy and ARSPD_USE>0)";
        LogDocs {
            messages: HashMap::from([
                ("AETR".into(), doc(control, &[("Elev", elevator), ("Thr", "Throttle output")])),
                (
                    "CTUN".into(),
                    doc("Control Tuning information", &[("As", airspeed), ("NavRoll", "desired roll")]),
                ),
            ]),
        }
    }

    fn ids(query: &str, docs: Option<&LogDocs>) -> Vec<String> {
        let all = messages();
        let hits = search(&all, docs, query);
        let id = |h: &MessageHit, f: &FieldHit| format!("{}.{}", all[h.message].name, all[h.message].fields[f.field].name);
        hits.iter().flat_map(|h| h.fields.iter().map(|f| id(h, f)).collect::<Vec<_>>()).collect()
    }

    #[test]
    fn letters_in_order_score_more_together_and_at_word_starts() {
        assert!(fuzzy("elev", "Elev") > fuzzy("elev", "PreElevator"));
        assert!(fuzzy("gpsalt", "GPS[0].Alt") > 0.0);
        assert!(fuzzy("nr", "NavRoll") > fuzzy("nr", "Gain"));
        assert_eq!(fuzzy("xyz", "NavRoll"), 0.0);
    }

    #[test]
    fn by_name_and_id_the_best_first() {
        let d = docs();
        assert_eq!(ids("gpsalt", Some(&d))[0], "GPS[0].Alt");
        assert_eq!(ids("gps.alt", Some(&d))[0], "GPS[0].Alt");
        assert_eq!(ids("nvrl", Some(&d)), ["CTUN.NavRoll"]);
        assert_eq!(ids("roll", Some(&d))[..2], ["AHR2.Roll", "CTUN.NavRoll"]);
    }

    #[test]
    fn by_what_they_are_with_a_typo_or_a_like_word() {
        let d = docs();
        let hits = search(&messages(), Some(&d), "mixer");
        let first = &hits[0];
        assert_eq!(first.fields.iter().map(|f| f.field).collect::<Vec<_>>(), [0, 1, 2]);
        assert!(first.fields[1].by_doc && first.fields[1].score == first.score);
        assert_eq!(ids("elevator", Some(&d))[0], "AETR.Elev");
        assert!(ids("airsped", Some(&d)).contains(&"CTUN.As".into()));
        let altitude = ids("altitude", None);
        assert!(["AHR2.Alt", "GPS[0].Alt"].iter().all(|x| altitude.contains(&(*x).into())));
        assert!(ids("throttle", None).contains(&"AETR.Thr".into()));
        assert_eq!(ids("deglatitude", Some(&d)), ["AHR2.Lat"]);
    }

    #[test]
    fn like_things_without_documentation() {
        assert_eq!(ids("airspeed", None), ["CTUN.As"]);
        assert!(ids("speed", None).contains(&"GPS[0].Spd".into()));
        assert_eq!(ids("elevator", None), ["AETR.Elev"]);
        assert!(ids("bank", None).contains(&"AHR2.Roll".into()));
    }

    #[test]
    fn every_word_must_match_and_none_is_everything() {
        let d = docs();
        assert_eq!(ids("gps alt", Some(&d)), ["GPS[0].Alt"]);
        assert_eq!(ids("", Some(&d)).len(), 10);
        assert!(ids("qqqq", Some(&d)).is_empty());
    }

    /// `cargo test --release -- --ignored how_long`
    #[test]
    #[ignore = "measures"]
    fn how_long_it_takes() {
        let d = docs();
        let all: Vec<_> = (0..500).flat_map(|_| messages()).collect();
        for q in ["e", "elevator output", "airsped"] {
            let start = std::time::Instant::now();
            let n = search(&all, Some(&d), q).len();
            println!("{q}: {n} messages of {} in {:?}", all.len(), start.elapsed());
        }
    }
}
