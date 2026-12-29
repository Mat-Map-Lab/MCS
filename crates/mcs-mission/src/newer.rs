//! `.mission` files with parts this build doesn't know, as a newer MCS writes them: what can be read
//! is, and [`Unknown`] says what wasn't. Such a file is never written over: what was left out would
//! be gone from it.
//!
//! The path flown stays as the file has it. MCS makes a survey's rows again from its settings, and
//! moves the rows held on a runway with it: with a setting it doesn't know it would make another
//! path. So such a survey or runway is left out whole, and its rows are plain waypoints.

use std::collections::BTreeSet;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::kml::{AltitudeMode, Shape};
use crate::missionfile::{GroundStations, LockAttr, LosCriterion, RingOrder, RingTurn, Runway, RunwayAim, Survey, SurveyPattern, SurveyStart};

/// What a file has that this build doesn't know, and left out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unknown {
    /// What wrote the file ("MCS 0.13.0"), if it says.
    pub by: Option<String>,
    /// Surveys whose rows are plain waypoints now.
    pub surveys: usize,
    /// Runways whose rows are held on none now.
    pub runways: usize,
    pub locks: usize,
    /// Shapes of overlays.
    pub shapes: usize,
    /// What Antenna LOS checks for: nothing passes for clear until the user chooses it.
    pub line_of_sight: bool,
    /// The names of other fields, each once.
    pub fields: BTreeSet<String>,
}

impl Unknown {
    /// Everything in the file was read.
    pub fn is_empty(&self) -> bool {
        (self.surveys, self.runways, self.locks, self.shapes) == (0, 0, 0, 0) && !self.line_of_sight && self.fields.is_empty()
    }

    /// In English, for the log and the programs without a window: "1 survey, 2 locks". Empty: none.
    pub fn parts(&self) -> String {
        let one = |n: usize, one: &str, more: &str| (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { more }));
        let fields: Vec<&str> = self.fields.iter().map(String::as_str).collect();
        [
            one(self.surveys, "survey", "surveys"),
            one(self.runways, "runway", "runways"),
            one(self.locks, "lock", "locks"),
            one(self.shapes, "overlay shape", "overlay shapes"),
            self.line_of_sight.then(|| "what Antenna LOS checks for".to_string()),
            one(fields.len(), "other setting", "other settings").map(|n| format!("{n} ({})", fields.join(", "))),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
    }

    /// One sentence about it, in English. None: nothing was left out.
    pub fn warning(&self) -> Option<String> {
        let by = self.by.as_ref().map(|b| format!(" (written by {b})")).unwrap_or_default();
        (!self.is_empty()).then(|| {
            format!(
                "The file{by} has parts this version doesn't know, which were left out: {}. Update MCS to read all of it.",
                self.parts()
            )
        })
    }
}

/// Takes out of `file` (without its header) what would keep it from being read.
pub(crate) fn leave_out(file: &mut Value, unknown: &mut Unknown) {
    let Some(file) = file.as_object_mut() else { return };
    let surveys = drop_odd(file, "surveys", survey_is_odd);
    let runways = drop_odd(file, "runways", runway_is_odd);
    unknown.surveys = surveys.len();
    unknown.runways = runways.len();
    let made_by = |row: &Map<String, Value>, key: &str, gone: &[Value]| row.get(key).is_some_and(|id| gone.contains(id));
    for list in ["home", "mission", "fence", "rally"] {
        let rows = match file.get_mut(list) {
            Some(Value::Array(rows)) => rows.as_mut_slice(),
            Some(home) => std::slice::from_mut(home),
            None => continue,
        };
        for row in rows.iter_mut().filter_map(Value::as_object_mut) {
            if made_by(row, "survey", &surveys) {
                row.remove("survey");
            }
            if made_by(row, "runway", &runways) {
                row.remove("runway");
            }
            if let Some(Value::Array(locks)) = row.get_mut("locks") {
                let had = locks.len();
                locks.retain(|l| !is_odd::<LockAttr>(Some(l)));
                unknown.locks += had - locks.len();
            }
        }
    }
    for overlay in file.get_mut("overlays").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(Value::Array(shapes)) = overlay.get_mut("shapes") {
            let had = shapes.len();
            shapes.retain(|s| !shape_is_odd(s));
            unknown.shapes += had - shapes.len();
        }
    }
    if let Some(gcs) = file.get_mut("gcs") {
        let mut odd = false;
        if let Some(gcs) = gcs.as_object_mut().filter(|g| is_odd::<LosCriterion>(g.get("criterion"))) {
            gcs.remove("criterion");
            odd = true;
        }
        // Whatever it is, it may make less of the path clear.
        odd |= has_unread::<GroundStations>("gcs", gcs);
        if odd && let Ok(mut read) = GroundStations::deserialize(&*gcs) {
            read.criterion_unknown = true;
            if let Ok(v) = serde_json::to_value(read) {
                *gcs = v;
                unknown.line_of_sight = true;
            }
        }
    }
}

/// The names of the fields in `file` that aren't in `read`, which is the same file written again.
/// `place`: the fields that lead to them, as "gcs/points"; "" for the file itself.
pub(crate) fn unread(place: &str, file: &Value, read: &Value, names: &mut BTreeSet<String>) {
    match (file, read) {
        (Value::Object(a), Value::Object(b)) => {
            // Each kind of shape has fields of its own.
            let kind = a.get("type").and_then(Value::as_str).filter(|_| place == "overlays/shapes");
            let known = left_out(&kind.map_or(place.to_string(), |k| format!("{place}:{k}")));
            for (name, v) in a {
                match b.get(name) {
                    Some(w) if place.is_empty() => unread(name, v, w, names),
                    Some(w) => unread(&format!("{place}/{name}"), v, w, names),
                    // A known field isn't written while it says nothing.
                    None if known.contains(&name.as_str()) && says_nothing(name, v) => {}
                    None => _ = names.insert(name.clone()),
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => a.iter().zip(b).for_each(|(v, w)| unread(place, v, w, names)),
        _ => {}
    }
}

/// The fields at a place that aren't written while they say nothing. Of any other, nobody here knows
/// what false means: it may be what isn't its default.
fn left_out(place: &str) -> &'static [&'static str] {
    match place {
        "" => &["runways"],
        "home" | "mission" | "fence" | "rally" => &["locks", "survey", "runway", "tangentEntry", "entryPoint"],
        "surveys" => &["circle", "line", "contour", "hidden"],
        "surveys/settings" => &["angleFollowsDrift", "linesDrift"],
        "runways" => &["angle", "aim", "height", "heightFrame", "ground", "far", "hidden"],
        "runways/far" => &["angle", "aim", "height", "heightFrame", "ground"],
        "gcs" => &["criterionUnknown"],
        "gcs/points" => &["hidden"],
        "overlays/shapes:polygon" => &["outerAlts", "holeAlts", "altitudeMode"],
        "overlays/shapes:line" => &["alts", "altitudeMode"],
        "overlays/shapes:point" => &["altitudeMode"],
        _ => &[],
    }
}

fn says_nothing(name: &str, v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => true,
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        Value::String(_) => name == "altitudeMode" && AltitudeMode::deserialize(v).is_ok_and(|m| m == AltitudeMode::default()),
        _ => false,
    }
}

/// A name or number that isn't one of `T`'s. What is neither is damage, found when all of it is read.
fn is_odd<T: DeserializeOwned>(v: Option<&Value>) -> bool {
    v.is_some_and(|v| (v.is_string() || v.is_number()) && T::deserialize(v).is_err())
}

/// Read as a `T`, something in it would be missing.
fn has_unread<T: DeserializeOwned + Serialize>(place: &str, v: &Value) -> bool {
    let mut names = BTreeSet::new();
    if let Some(read) = T::deserialize(v).ok().and_then(|t| serde_json::to_value(t).ok()) {
        unread(place, v, &read, &mut names);
    }
    !names.is_empty()
}

fn survey_is_odd(v: &Value) -> bool {
    let of = |name: &str| v.get("settings").and_then(|s| s.get(name));
    is_odd::<SurveyPattern>(of("pattern"))
        || is_odd::<SurveyStart>(of("start"))
        || is_odd::<RingOrder>(of("rings"))
        || is_odd::<RingTurn>(of("turn"))
        || has_unread::<Survey>("surveys", v)
}

fn runway_is_odd(v: &Value) -> bool {
    is_odd::<RunwayAim>(v.get("aim")) || is_odd::<RunwayAim>(v.get("far").and_then(|f| f.get("aim"))) || has_unread::<Runway>("runways", v)
}

fn shape_is_odd(v: &Value) -> bool {
    let kind = v.get("type").and_then(Value::as_str);
    kind.is_some_and(|k| !["polygon", "line", "point"].contains(&k))
        || is_odd::<AltitudeMode>(v.get("altitudeMode"))
        || has_unread::<Shape>("overlays/shapes", v)
}

/// Takes the odd ones out of a list. Their ids.
fn drop_odd(file: &mut Map<String, Value>, list: &str, odd: impl Fn(&Value) -> bool) -> Vec<Value> {
    let mut gone = Vec::new();
    if let Some(Value::Array(all)) = file.get_mut(list) {
        all.retain(|v| {
            let odd = odd(v);
            if odd {
                gone.push(v.get("id").cloned().unwrap_or_default());
            }
            !odd
        });
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::missionfile::{self, PlanFile, has_more, open, parse};
    use serde_json::json;

    const EVERYTHING: &str = include_str!("../tests/fixtures/released/0.11.1-everything.mission");

    /// The file with a change, and what is read of it.
    fn changed(change: impl FnOnce(&mut Value)) -> (PlanFile, Unknown) {
        let mut v: Value = serde_json::from_str(EVERYTHING).unwrap();
        v["generator"] = json!("MCS 0.13.0");
        change(&mut v);
        let text = v.to_string();
        let (plan, unknown) = open(&text).unwrap();
        assert_eq!(has_more(&text), !unknown.is_empty());
        (plan, unknown)
    }

    fn items(p: &PlanFile) -> Vec<crate::MissionItem> {
        p.home.iter().chain(&p.mission).map(|r| r.item.clone()).filter(|i| !i.param4.is_nan()).collect()
    }

    #[test]
    fn a_file_with_nothing_unknown_gives_no_warning() {
        let (plan, unknown) = changed(|_| {});
        assert!(unknown.is_empty() && unknown.warning().is_none(), "{unknown:?}");
        assert_eq!(plan.surveys.len(), 10);
        // Written by hand: known fields that say nothing.
        let (_, unknown) = changed(|v| {
            v["rally"][0]["locks"] = json!([]);
            v["runways"][0]["hidden"] = json!(false);
            v["surveys"][0]["settings"]["angleFollowsDrift"] = json!(false);
            v["surveys"][0]["settings"]["linesDrift"] = json!(false);
            v["overlays"][0]["shapes"][0]["altitudeMode"] = json!("clampToGround");
        });
        assert!(unknown.is_empty(), "{unknown:?}");
        // Of others nobody here knows what false means.
        for nothing in [json!(false), json!(null), json!([])] {
            let (_, unknown) = changed(|v| v["surveys"][0]["settings"]["terrain"] = nothing);
            assert_eq!(unknown.surveys, 1);
        }
        // Nor of a name that is known, but not there.
        fn follows_a_line(v: &mut Value) -> &mut Value {
            let mut all = v["surveys"].as_array_mut().unwrap().iter_mut();
            all.find(|s| s["line"].is_object()).unwrap()
        }
        let changes: [fn(&mut Value); 6] = [
            |v| follows_a_line(v)["line"]["alts"] = json!([]),
            |v| follows_a_line(v)["line"]["altitudeMode"] = json!("clampToGround"),
            |v| v["surveys"][0]["settings"]["hidden"] = json!(false),
            |v| v["mission"][0]["hidden"] = json!(false),
            |v| v["runways"][0]["far"] = json!({ "hidden": false }),
            |v| v["locks"] = json!([]),
        ];
        for change in changes {
            assert!(!changed(change).1.is_empty());
        }
    }

    /// `left_out` names every field that isn't written at its default, where it is.
    #[test]
    fn known_fields_that_say_nothing_give_no_warning_anywhere() {
        let lists: [(&str, &[&str]); 7] = [
            ("/mission/0", &["mission"]),
            ("/fence/0", &["fence"]),
            ("/rally/0", &["rally"]),
            ("/surveys/0", &["surveys"]),
            ("/runways/0", &["runways"]),
            ("/gcs", &["gcs"]),
            ("/gcs/points/0", &["gcs/points"]),
        ];
        for (at, places) in lists {
            for name in places.iter().flat_map(|p| left_out(p)) {
                let (_, unknown) = changed(|v| {
                    let empty = match *name {
                        "locks" => json!([]),
                        "hidden" | "tangentEntry" | "entryPoint" | "criterionUnknown" => json!(false),
                        _ => json!(null),
                    };
                    v.pointer_mut(at).unwrap()[*name] = empty;
                });
                assert!(unknown.is_empty(), "{at} {name}: {unknown:?}");
            }
        }
        let shape = |s: Value| changed(|v| v["overlays"][0]["shapes"] = json!([s])).1;
        for (kind, name) in [("polygon", "outerAlts"), ("polygon", "holeAlts"), ("line", "alts")] {
            let mut v: Value = serde_json::from_str(EVERYTHING).unwrap();
            let shapes = v["overlays"][0]["shapes"].as_array_mut().unwrap();
            let mut s = shapes.iter().find(|s| s["type"] == kind).unwrap().clone();
            s[name] = json!([]);
            assert!(shape(s.clone()).is_empty(), "{kind} {name}");
            s["hidden"] = json!(false);
            assert_eq!(shape(s).shapes, 1);
        }
    }

    #[test]
    fn a_byte_order_mark_or_a_bad_byte_hides_nothing() {
        let newer = EVERYTHING.replacen('{', "{\"weather\":1,", 1);
        assert!(has_more(&newer) && has_more(format!("\u{feff}{newer}")) && !has_more(format!("\u{feff}{EVERYTHING}")));
        let bad: Vec<u8> = newer.replace("Everything", "~").bytes().map(|b| if b == b'~' { 0xff } else { b }).collect();
        assert!(String::from_utf8(bad.clone()).is_err() && has_more(bad));
    }

    #[test]
    fn an_unknown_line_of_sight_check_passes_nothing_for_clear() {
        let changes: [fn(&mut Value); 3] = [
            |g| g["criterion"] = json!("f5800"),
            |g| g["rainFade"] = json!(3.0),
            |g| g["points"][0]["gain"] = json!(false),
        ];
        for change in changes {
            let (plan, unknown) = changed(|v| change(&mut v["gcs"]));
            assert!(unknown.line_of_sight && unknown.fields.is_empty() && plan.gcs.criterion_unknown);
            assert_eq!(plan.gcs.points.len(), 1);
            // Kept in a copy, which has nothing unknown in it.
            let (copy, unknown) = open(&missionfile::write(&plan, "MCS test").unwrap()).unwrap();
            assert!(copy.gcs.criterion_unknown && unknown.is_empty());
        }
        assert!(!parse(EVERYTHING).unwrap().gcs.criterion_unknown);
    }

    #[test]
    fn an_unknown_survey_is_left_out_and_its_path_stays() {
        let was = parse(EVERYTHING).unwrap();
        let id = was.mission.iter().find_map(|r| r.survey).unwrap();
        let changes: [fn(&mut Value); 4] = [
            |s| s["settings"]["pattern"] = json!("star"),
            |s| s["settings"]["start"] = json!("center"),
            |s| s["settings"]["stagger"] = json!(12.5),
            |s| s["ellipse"] = json!({ "a": 1 }),
        ];
        for change in changes {
            let (plan, unknown) = changed(|v| {
                let mut all = v["surveys"].as_array_mut().unwrap().iter_mut();
                change(all.find(|s| s["id"] == id).unwrap());
            });
            assert_eq!((unknown.surveys, unknown.parts().as_str()), (1, "1 survey"));
            assert_eq!(plan.surveys.len(), was.surveys.len() - 1);
            assert!(plan.mission.iter().all(|r| r.survey.is_none()));
            assert_eq!(items(&plan), items(&was));
        }
    }

    #[test]
    fn an_unknown_runway_holds_no_row() {
        let was = parse(EVERYTHING).unwrap();
        for at in ["aim", "far"] {
            let (plan, unknown) = changed(|v| match at {
                "aim" => v["runways"][0]["aim"] = json!("displaced"),
                _ => v["runways"][0]["far"]["flare"] = json!(3),
            });
            assert_eq!((unknown.runways, plan.runways.len()), (1, was.runways.len() - 1));
            assert!(plan.mission.iter().all(|r| r.runway.is_none()));
            assert_eq!(items(&plan), items(&was));
        }
    }

    #[test]
    fn unknown_locks_shapes_and_fields_are_counted() {
        let (plan, unknown) = changed(|v| {
            v["mission"][1]["locks"] = json!(["pos", "speed", "time"]);
            v["overlays"][0]["shapes"][0]["type"] = json!("ellipse");
            v["gcs"]["criterion"] = json!("f5800");
            v["weather"] = json!({ "wind": 5 });
            for row in v["mission"].as_array_mut().unwrap() {
                row["tag"] = json!("x");
            }
        });
        assert_eq!(plan.mission[1].locks, [LockAttr::Pos]);
        assert_eq!(
            unknown.warning().unwrap(),
            "The file (written by MCS 0.13.0) has parts this version doesn't know, which were left out: \
             2 locks, 1 overlay shape, what Antenna LOS checks for, 2 other settings (tag, weather). Update MCS to read all of it."
        );
    }

    #[test]
    fn damage_is_still_an_error() {
        for (path, bad) in [
            ("/mission/0/command", json!("x")),
            ("/surveys/0/area", json!(7)),
            ("/mission/1/locks", json!(5)),
        ] {
            let mut v: Value = serde_json::from_str(EVERYTHING).unwrap();
            *v.pointer_mut(path).unwrap() = bad;
            let e = open(&v.to_string()).unwrap_err();
            assert!(e.starts_with("damaged .mission file"), "{path}: {e}");
            assert!(!has_more(v.to_string()));
        }
    }

    #[test]
    fn a_file_of_a_newer_version_has_more_and_is_not_opened() {
        let text = format!("{{\"format\":\"mcs-mission\",\"version\":{}}}", missionfile::VERSION + 1);
        assert!(has_more(&text) && open(&text).unwrap_err().contains("update MCS"));
        assert!(!has_more("not a mission"));
    }
}
