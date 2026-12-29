//! The tools as an assistant sees them, and where each call goes.

use serde_json::{Map, Value, json};

use crate::ops::{self, Call, MAX_CHANGES, MAX_ITEMS, family_named};
use crate::{LIVE, files, live, put, view};

struct Tool {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    /// Its arguments beside the mission's, and which must be given.
    properties: Value,
    required: &'static [&'static str],
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// About no mission.
    Free,
    Reads,
    Adds,
    /// Changes or takes away what is there.
    Changes,
    /// Writes a new file.
    Writes,
}

fn number(about: &str) -> Value {
    json!({ "type": "number", "description": about })
}

fn text(about: &str) -> Value {
    json!({ "type": "string", "description": about })
}

fn vehicle() -> Value {
    json!({ "type": "string", "enum": ["plane", "copter", "rover", "sub"] })
}

fn frame() -> Value {
    json!({
        "type": "string", "enum": ["relative", "absolute", "terrain"],
        "description": "What alt is measured from: home (the default), sea level, or the ground below"
    })
}

fn list(of: &[&str]) -> Value {
    json!({ "type": "string", "enum": of })
}

fn point() -> Value {
    json!({ "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 })
}

fn points(about: &str, fewest: usize) -> Value {
    json!({ "type": "array", "items": point(), "minItems": fewest, "maxItems": MAX_ITEMS, "description": about })
}

fn rows() -> Value {
    json!({ "type": "array", "items": { "type": "integer", "minimum": 1 }, "minItems": 1 })
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

fn fields() -> Value {
    json!({
        "type": "object", "additionalProperties": { "type": "number" },
        "description": "The command's own values by field name, as list_commands gives them, such as {\"radius\": 80, \"turns\": 2}"
    })
}

fn circle() -> Value {
    object(
        json!({ "lat": number("Degrees"), "lon": number("Degrees"), "radius": number("Meters") }),
        &["lat", "lon", "radius"],
    )
}

fn item(more: Value, required: &[&str]) -> Value {
    let mut p = json!({
        "command": text("Its name, such as WAYPOINT, TAKEOFF, LOITER_TURNS, DO_JUMP"),
        "lat": number("Degrees"), "lon": number("Degrees"), "alt": number("Meters, measured from what frame says"),
        "frame": frame(), "fields": fields(),
    });
    for (key, v) in more.as_object().into_iter().flatten() {
        put(&mut p, key, v.clone());
    }
    object(p, required)
}

fn all() -> Vec<Tool> {
    vec![
        Tool {
            name: "list_commands",
            title: "List mission commands",
            description: "The mission commands a vehicle type has, whether each takes a position and an altitude, and the fields it takes.",
            properties: json!({ "vehicle": vehicle() }),
            required: &["vehicle"],
            kind: Kind::Free,
        },
        Tool {
            name: "get_mission",
            title: "Read a mission",
            description: "Read a mission: home, the commands with the leg to each, the fence, the rally points and the surveys, and the revision \
                that changes naming rows must give. pathLength adds each leg once: jumps and turns are not in it.",
            properties: json!({
                "list": list(&["mission", "fence", "rally"]),
                "from": { "type": "integer", "minimum": 1, "description": "The first row wanted, for a long list" },
                "limit": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Most rows of each list; 200 when not given" },
            }),
            required: &[],
            kind: Kind::Reads,
        },
        Tool {
            name: "check_mission",
            title: "Check a mission",
            description: "Look for mistakes: commands the vehicle doesn't have, missing positions, jumps to nowhere, surveys without a path and, for \
                \"live\", legs too close to the terrain. notChecked says what it did not look at. Finding nothing doesn't make a mission safe.",
            properties: json!({}),
            required: &[],
            kind: Kind::Reads,
        },
        Tool {
            name: "create_mission",
            title: "Create a mission file",
            description: "Make a new, empty .mission file. A file that exists is never overwritten.",
            properties: json!({ "path": text("The full path of the new file, ending in .mission"), "name": text("The mission's name") }),
            required: &["path"],
            kind: Kind::Writes,
        },
        Tool {
            name: "convert_mission",
            title: "Copy or convert a mission",
            description: "Write a mission into another file, in the format its ending says: .mission (everything), .plan (QGroundControl), .waypoints, \
                .fence or .rally (Mission Planner, one list each), .kml. Reads all of these too, so other programs' files can be made a .mission \
                file to edit. From \"live\" it saves a copy of the mission open in MCS. What the format can't hold is listed in lost.",
            properties: json!({
                "from": text("The full path of a file, or \"live\""),
                "to": text("The full path of the file to write"),
                "vehicle": vehicle(),
                "overwrite": { "type": "boolean", "description": "Replace the file if there is one. Ask the user first." },
            }),
            required: &["from", "to"],
            kind: Kind::Changes,
        },
        Tool {
            name: "set_home",
            title: "Set home",
            description: "Set the planned home position.",
            properties: json!({
                "lat": number("Degrees"), "lon": number("Degrees"),
                "altMsl": number("Meters above sea level. For \"live\" it can be left out: MCS uses the ground's height there"),
            }),
            required: &["lat", "lon"],
            kind: Kind::Changes,
        },
        Tool {
            name: "add_items",
            title: "Add mission commands",
            description: "Add commands to the mission, in order, at its end or before a row. DO_JUMP's jumpTo is a row number as it is after they \
                were added, so it needs revision; jumps already there follow their rows.",
            properties: json!({
                "items": { "type": "array", "minItems": 1, "maxItems": MAX_ITEMS, "items": item(json!({}), &["command"]) },
                "before": { "type": "integer", "minimum": 1, "description": "The row they go before (needs revision); at the end when not given" },
            }),
            required: &["items"],
            kind: Kind::Adds,
        },
        Tool {
            name: "update_items",
            title: "Change items",
            description: "Change rows of the mission, the fence or the rally points; what isn't given stays. Giving another command clears the old \
                one's fields. All changes are made, or none. Rows the user locked stay: a change they don't allow is refused.",
            properties: json!({
                "list": list(&["mission", "fence", "rally"]),
                "changes": {
                    "type": "array", "minItems": 1, "maxItems": MAX_CHANGES,
                    "items": item(json!({ "row": { "type": "integer", "minimum": 1 } }), &["row"])
                },
            }),
            required: &["changes", "revision"],
            kind: Kind::Changes,
        },
        Tool {
            name: "delete_items",
            title: "Delete items",
            description: "Delete rows of the mission, the fence or the rally points. A survey is one thing: deleting any of its rows deletes all of it.",
            properties: json!({ "list": list(&["mission", "fence", "rally"]), "rows": rows() }),
            required: &["rows", "revision"],
            kind: Kind::Changes,
        },
        Tool {
            name: "move_items",
            title: "Move mission commands",
            description: "Move rows of the mission, together and in their order, before another row. Jumps follow their rows.",
            properties: json!({
                "rows": rows(),
                "before": { "type": "integer", "minimum": 1, "description": "The row they go before, as numbered now; one past the last: to the end" },
            }),
            required: &["rows", "before", "revision"],
            kind: Kind::Changes,
        },
        Tool {
            name: "add_fence",
            title: "Add to the geofence",
            description: "Add one zone to the geofence, or set its return point (an existing one is moved).",
            properties: json!({
                "zone": { "type": "string", "enum": ["inclusion", "exclusion"], "description": "The vehicle must stay inside it, or out of it. Not for returnPoint" },
                "shape": {
                    "description": "One of polygon, circle and returnPoint",
                    "oneOf": [
                        object(json!({ "polygon": points("Corners as [lat, lon], in order", 3) }), &["polygon"]),
                        object(json!({ "circle": circle() }), &["circle"]),
                        object(json!({ "returnPoint": point() }), &["returnPoint"]),
                    ]
                },
            }),
            required: &["shape"],
            kind: Kind::Adds,
        },
        Tool {
            name: "add_rally_points",
            title: "Add rally points",
            description: "Add rally points: places to return to instead of home.",
            properties: json!({
                "points": {
                    "type": "array", "minItems": 1, "maxItems": MAX_ITEMS,
                    "items": object(json!({ "lat": number("Degrees"), "lon": number("Degrees"), "alt": number("Meters"), "frame": frame() }), &["lat", "lon", "alt"])
                },
            }),
            required: &["points"],
            kind: Kind::Adds,
        },
        Tool {
            name: "add_survey",
            title: "Add a survey",
            description: "Cover an area with waypoints MCS makes and keeps together: mapping lines, a search pattern, or a strip along a road or river. \
                Goes at the mission's end, or after a row.",
            properties: json!({
                "area": {
                    "description": "One of polygon, circle and line",
                    "oneOf": [
                        object(json!({ "polygon": points("Corners as [lat, lon], in order", 3) }), &["polygon"]),
                        object(json!({ "circle": circle() }), &["circle"]),
                        object(json!({ "line": object(json!({ "points": points("[lat, lon], in order", 2), "width": number("Of the strip, meters") }), &["points", "width"]) }), &["line"]),
                    ]
                },
                "alt": number("Meters, measured from what frame says"),
                "frame": frame(),
                "name": text("What the user sees it called"),
                "after": { "type": "integer", "minimum": 1, "description": "The row it goes after (needs revision)" },
                "settings": survey_settings(),
            }),
            required: &["area", "alt"],
            kind: Kind::Adds,
        },
        Tool {
            name: "undo",
            title: "Undo",
            description: "Take back the last change made through these tools. Only for \"live\", and never a change the user made.",
            properties: json!({}),
            required: &[],
            kind: Kind::Changes,
        },
    ]
}

/// As `missionfile::SurveySettings`.
fn survey_settings() -> Value {
    let whole = |about: &str| json!({ "type": "integer", "description": about });
    let on = |about: &str| json!({ "type": "boolean", "description": about });
    let mut o = object(
        json!({
            "pattern": {
                "type": "string",
                "enum": ["lines", "crosshatch", "zigzag", "concentric", "spiral", "sector", "square", "contour", "loops", "racetrack", "figure8"],
                "description": "lines (the default of a polygon and a line), sector (of a circle). crosshatch, concentric, spiral and contour cover an area (contour: round a mountain from the top down, alt is above the ground, only for \"live\"); loops, racetrack and figure8 need a line"
            },
            "spacing": number("Between lines or rings, meters; contour: how much lower each circuit is"),
            "angle": number("Direction of the lines, degrees true; 0 is north / south"),
            "overshoot": number("How far lines go past the edge, to turn outside it, meters"),
            "margin": number("How far inside the edge the first line or ring is, meters"),
            "start": { "description": "\"auto\" (nearest the waypoint before) or a corner of the grid, 0 to 3" },
            "skip": whole("Lines skipped between passes, for wider turns"),
            "sectors": whole("Sector search: passes through the center, an odd number from 3 to 15"),
            "rings": list(&["inward", "outward"]),
            "turn": list(&["cw", "ccw"]),
            "speed": number("Searches, and lines with linesDrift: m/s; 0 is the vehicle's own"),
            "driftSpeed": number("Searches: how fast the center drifts, m/s"),
            "driftDir": number("Searches: where it drifts, degrees true"),
            "angleFollowsDrift": on("Searches: while it drifts, the first leg goes where the drift does, not along angle, as search crews fly it. On in a new survey unless angle is given"),
            "linesDrift": on("Lines and crosshatch over an area: they move with the drift too, along it unless angle is given. Needs speed"),
            "camDist": number("Trigger the camera every so many meters; 0: no camera commands"),
            "laps": whole("Racetrack and figure8: times round; -1 is forever"),
            "tangentEntry": on("Loiters are flown into on a tangent"),
            "loiterTurns": on("A plane's turns and rings are loiters, not waypoints"),
            "turnRadius": number("The tightest of those turns, meters; 0 is the plane's own"),
        }),
        &[],
    );
    put(&mut o, "description", json!("What isn't given has MCS's default"));
    o
}

/// For `tools/list`, always in the same order.
pub fn definitions() -> Vec<Value> {
    all().into_iter().map(definition).collect()
}

fn definition(t: Tool) -> Value {
    let mut properties = t.properties;
    let mut required = t.required.to_vec();
    if matches!(t.kind, Kind::Reads | Kind::Adds | Kind::Changes) && t.name != "convert_mission" {
        let mission = text("The full path of a .mission file, or \"live\" for the mission open in MCS");
        put(&mut properties, "mission", mission);
        let mut whose = vehicle();
        let about = "What the mission is for. Needed for a file, which doesn't say; \"live\" has the one MCS plans for";
        put(&mut whose, "description", json!(about));
        put(&mut properties, "vehicle", whose);
        required.insert(0, "mission");
        if t.kind != Kind::Reads {
            let revision = text("The revision get_mission gave. The change is refused if the mission changed since");
            put(&mut properties, "revision", revision);
        }
    }
    json!({
        "name": t.name,
        "title": t.title,
        "description": t.description,
        "inputSchema": object(properties, &required),
        "annotations": {
            "readOnlyHint": matches!(t.kind, Kind::Free | Kind::Reads),
            "destructiveHint": t.kind == Kind::Changes,
            "openWorldHint": false,
        },
    })
}

pub fn exists(name: &str) -> bool {
    all().iter().any(|t| t.name == name)
}

fn take_text(args: &mut Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match args.remove(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(format!("{key} must be a text.")),
    }
}

pub(crate) fn take_vehicle(args: &mut Map<String, Value>) -> Result<Option<u8>, String> {
    let name = take_text(args, "vehicle")?;
    name.map(|n| family_named(&n).ok_or_else(|| format!("There is no vehicle type {n}: plane, copter, rover or sub.")))
        .transpose()
}

pub fn call(name: &str, args: &Value) -> Result<Value, String> {
    let mut args = args.as_object().cloned().ok_or("The arguments must be an object.")?;
    let vehicle = take_vehicle(&mut args)?;
    match name {
        "list_commands" => return vehicle.map(view::commands).ok_or_else(|| "vehicle is needed.".into()),
        "create_mission" => return files::create(&ops::read(&args)?),
        "convert_mission" => return files::convert(&ops::read(&args)?, vehicle),
        _ => {}
    }
    let mission = take_text(&mut args, "mission")?.ok_or("mission is needed: the path of a .mission file, or \"live\".")?;
    let call = Call {
        tool: name.into(),
        revision: take_text(&mut args, "revision")?,
        vehicle,
        args,
    };
    if mission == LIVE {
        live::ask(&call)
    } else {
        files::run(mission.as_ref(), &call)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcs_mission::missionfile::SurveySettings;

    #[test]
    fn every_tool_is_described_and_named_well() {
        for t in definitions() {
            let name = t["name"].as_str().unwrap();
            assert!(name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'), "{name}");
            let s = &t["inputSchema"];
            assert_eq!(s["type"], "object");
            for r in s["required"].as_array().unwrap() {
                assert!(s["properties"].get(r.as_str().unwrap()).is_some(), "{name}: {r}");
            }
        }
    }

    /// A setting added to surveys is offered here too.
    #[test]
    fn surveys_have_all_their_settings() {
        let has = serde_json::to_value(SurveySettings {
            angle_follows_drift: true,
            lines_drift: true,
            ..Default::default()
        })
        .unwrap();
        let mut has: Vec<&String> = has.as_object().unwrap().keys().filter(|k| *k != "alt" && *k != "frame").collect();
        let offered = survey_settings();
        let mut offered: Vec<&String> = offered["properties"].as_object().unwrap().keys().collect();
        has.sort();
        offered.sort();
        assert_eq!(has, offered);
    }
}
