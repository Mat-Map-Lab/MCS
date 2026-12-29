//! `.mission` files: MCS's own plan file, holding everything PLAN edits in one place: the
//! mission (with home), the geofence, the rally points, the survey areas that made mission rows,
//! the map overlays, the ground stations (Antenna LOS), and the editor's locks. JSON (UTF-8,
//! pretty-printed so it diffs well).
//!
//! Vehicle items are kept as the vehicle stores them ([`MissionItem`]: P1-P4, x / y / z,
//! unconverted), so a `.waypoints` file round-trips through a `.mission` file unchanged. A
//! survey's rows are kept with it and never made again on load: an old file opens as the mission
//! that flew, even if the survey generator changes later. Fence vertices are kept as the flat run
//! the vehicle stores (P1 = vertex count); the editor rebuilds the polygons on load.
//!
//! Compatibility: people keep and share these files, so every file a released MCS wrote (0.6.0 was
//! the first) must go on opening with nothing lost, before 1.0 too:
//! - Add, don't change: a new field is optional, and its default means what files without it meant.
//!   A field or a stored name is never renamed, removed, or given another meaning or unit.
//! - A new field isn't written while it has its default (`skip_serializing_if`): an older MCS warns
//!   about every field it doesn't know, and should only where something is lost.
//! - An addition leaves [`VERSION`] alone, so an older MCS opens the file too, without what it doesn't
//!   know, says so and never writes over it ([`crate::newer`], from 0.12.0). Earlier ones drop a field
//!   they don't know, and refuse the whole file over a name (a survey pattern, a lock).
//! - [`VERSION`] goes up only when an older MCS would misread the file, as it then can't open it.
//!   That change comes with an upgrade step in [`parse`] from every earlier version.
//!
//! `tests/fixtures/released/` has files as releases wrote them: add to them, never edit one.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::MissionItem;
use crate::kml::Shape;
use crate::newer::{self, Unknown};

/// The value of the `format` field: what makes a JSON file a `.mission` file.
pub const FORMAT: &str = "mcs-mission";
/// The version this build reads and writes.
pub const VERSION: u32 = 1;

/// Everything in a `.mission` file except its header (`format`, `version`, `generator`, which
/// [`write`] adds and [`parse`] checks).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanFile {
    /// The plan's name, for the user (may be empty).
    pub name: String,
    /// The user's notes (may be empty).
    pub notes: String,
    /// Home: ArduPilot's mission item 0. Null for none (PX4 has no home item).
    pub home: Option<PlanRow>,
    /// The mission, in vehicle order, without home.
    pub mission: Vec<PlanRow>,
    /// The geofence (commands 5000-5004), in vehicle order.
    pub fence: Vec<PlanRow>,
    /// The rally points (command 5100), in vehicle order.
    pub rally: Vec<PlanRow>,
    /// The survey areas and their settings; the mission rows each one made carry its id.
    pub surveys: Vec<Survey>,
    /// Shapes drawn on the maps for reference (from KML / KMZ files), never sent to the vehicle.
    pub overlays: Vec<MapOverlay>,
    /// The ground stations whose line of sight to the path a map's Antenna LOS
    /// checks, and the radio it checks for; never sent to the vehicle.
    pub gcs: GroundStations,
    /// The runways drawn on the plan, whose approaches mission rows can be held on
    /// ([`PlanRow::runway`]); never sent to the vehicle.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub runways: Vec<Runway>,
}

/// A runway: a line from its threshold to its far end, landed on from either.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Runway {
    pub id: u32,
    pub name: String,
    /// The threshold, degrees.
    pub lat: f64,
    pub lon: f64,
    /// The far end, degrees: the threshold when landing the other way.
    pub end_lat: f64,
    pub end_lon: f64,
    /// The approach to the threshold.
    #[serde(flatten)]
    pub approach: RunwayApproach,
    /// The approach to the far end. None: nothing set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub far: Option<RunwayApproach>,
    /// Not drawn on the maps.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// The approach to one end of a runway.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunwayApproach {
    /// The approach angle, degrees above horizontal: waypoints held on the approach are at its
    /// height. None: their altitudes are free.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    /// Where on the runway the approach angle leads to. None: the end landed over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aim: Option<RunwayAim>,
    /// The approach angle's height at the aim point, m in `height_frame`. None: 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// What `height` is measured from, as a waypoint's altitude frame: 0 sea level, 3 home,
    /// 10 the ground at the aim point. None: the ground.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_frame: Option<u8>,
    /// The ground at the aim point, m MSL, as looked up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<f64>,
}

/// An aim point: how far down the runway, from the end landed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunwayAim {
    /// The end landed over.
    Start,
    Quarter,
    Third,
    Half,
    /// The other end.
    End,
}

/// The plan's ground stations (Antenna LOS): home is one (while `home` is on), and each of
/// `points` another (another crew's, to hand the link over to). All share the radio
/// (`criterion`) and Earth curvature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroundStations {
    /// Home (the vehicle's, else the mission's) is a ground station.
    pub home: bool,
    /// Its antenna's height above the ground (m).
    pub home_height: f64,
    pub points: Vec<GcsPoint>,
    /// What must be clear of the terrain.
    pub criterion: LosCriterion,
    /// The file it is from said it in a way this build doesn't know (`crate::newer`): nothing passes
    /// for clear until one is chosen.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub criterion_unknown: bool,
    /// The custom Fresnel zone: frequency (MHz, as radios are labeled) and % of its radius clear.
    pub custom_mhz: f64,
    pub custom_pct: f64,
    /// Earth curvature, with the effective Earth radius factor k.
    pub curvature: bool,
    pub k_factor: f64,
    /// The speed obstructed stretches are timed at (m/s); null: the vehicle's cruise airspeed.
    pub cruise: Option<f64>,
}

impl Default for GroundStations {
    /// The Antenna LOS plugin's defaults: a 5 ft mast at home, geometric line of sight, curvature
    /// with k = 4/3 (the UI's map3d/antennaLos.ts).
    fn default() -> Self {
        GroundStations {
            home: true,
            home_height: 1.524,
            points: Vec::new(),
            criterion: LosCriterion::Geometric,
            criterion_unknown: false,
            custom_mhz: 2400.0,
            custom_pct: 60.0,
            curvature: true,
            k_factor: 4.0 / 3.0,
            cruise: None,
        }
    }
}

/// A ground station placed on the map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcsPoint {
    pub id: u32,
    pub name: String,
    /// Degrees.
    pub lat: f64,
    pub lon: f64,
    /// Its antenna's height above the ground (m).
    pub height: f64,
    /// CSS color of its marker (on the maps, and beside its name where the path is hovered).
    pub color: String,
    /// Its line of sight is checked.
    pub enabled: bool,
    /// Not drawn on the maps.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// What must be clear between an antenna and the path: the line only, or part of the first
/// Fresnel zone (the Antenna LOS plugin's choices).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LosCriterion {
    /// The straight line only.
    #[default]
    Geometric,
    /// 2.4 GHz, 60% of the first Fresnel zone.
    F2400,
    /// 900 MHz, 30% of the first Fresnel zone.
    F900,
    /// The plan's frequency and clearance.
    Custom,
}

/// A vehicle item and what the editor keeps with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanRow {
    #[serde(flatten)]
    pub item: MissionItem,
    /// What is locked on this row (mission and home only; editor state, never sent).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locks: Vec<LockAttr>,
    /// The survey that made this row (mission only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub survey: Option<u32>,
    /// The runway whose approach this row is held on: its position stays on the runway's
    /// extended centerline (mission only; editor state, never sent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runway: Option<u32>,
    /// A loiter flown into on a tangent: the editor keeps the waypoint before it (`entry_point`)
    /// on its circle, where the leg to it meets the circle going the loiter's way round (mission only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tangent_entry: bool,
    /// The waypoint the editor made and keeps for the `tangent_entry` loiter after it (mission only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub entry_point: bool,
}

impl PlanRow {
    /// A row with nothing kept beside the item.
    pub fn plain(item: MissionItem) -> Self {
        PlanRow {
            item,
            locks: Vec::new(),
            survey: None,
            runway: None,
            tangent_entry: false,
            entry_point: false,
        }
    }
}

/// A lock on a mission row (the UI's mission/constraints.ts says what each holds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LockAttr {
    /// Position.
    Pos,
    /// Altitude.
    Alt,
    /// Length of the leg to the row.
    Dist,
    /// Bearing of the leg to the row.
    Bearing,
    /// Climb / descent angle of the leg to the row.
    Aoc,
}

/// A survey area and its settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Survey {
    pub id: u32,
    pub name: String,
    /// The area's corners as [lat, lon] in degrees, in order (not closed: the last joins the first).
    pub area: Vec<[f64; 2]>,
    /// The area is a circle, edited by its center and radius: `area` is its outline, made from
    /// them (a reader that doesn't know circles has the outline).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circle: Option<SurveyCircle>,
    /// The survey follows a line (a road, a river): `area` is the outline of the strip along it,
    /// made from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<SurveyLine>,
    /// A contour search's path, which comes from the terrain and not only from the settings: kept, so
    /// that a file opens the same where the terrain isn't known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contour: Option<SurveyContour>,
    #[serde(default)]
    pub settings: SurveySettings,
    /// Not drawn on the maps.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// A survey area given as a point and a radius.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveyCircle {
    /// Degrees.
    pub lat: f64,
    pub lon: f64,
    /// Meters.
    pub radius: f64,
}

/// A survey along a line: the points it goes through and how wide a strip it covers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveyLine {
    /// [lat, lon] in degrees, in order.
    pub points: Vec<[f64; 2]>,
    /// Meters, half on each side of the line.
    pub width: f64,
}

/// The path of a contour search, and what it was worked out for: it is worked out again when that is
/// no longer what the survey says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveyContour {
    /// In the order flown: degrees, and the height (m above mean sea level) that the survey's altitude
    /// is measured from there.
    pub points: Vec<[f64; 3]>,
    pub circuits: u32,
    /// The survey's then.
    pub area: Vec<[f64; 2]>,
    pub spacing: f64,
    pub margin: f64,
    pub alt: f64,
    pub turn: RingTurn,
}

/// How a survey covers its area (the UI's mission/survey.ts makes the path from these).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SurveySettings {
    pub pattern: SurveyPattern,
    /// Distance between lines / rings (m); zigzag: between turns on the same side; contour: how much
    /// lower each circuit is.
    pub spacing: f64,
    /// Direction of the lines, degrees true (0 = flown north / south). Crosshatch adds angle + 90;
    /// zigzag legs run diagonally across it. Sector and square: the first leg out from the center.
    pub angle: f64,
    /// Lines go on past the area's edge by this much at each end (m), to turn outside it.
    pub overshoot: f64,
    /// The first line / ring is this far inside the boundary (m); 0 = on it.
    pub margin: f64,
    /// Where lines start: "auto" (next to the waypoint before the survey) or a corner of the
    /// grid, 0-3 (along a line: 0 / 1 its first point, left / right side; 2 / 3 its last). The type is enforced by the `survey_start_*` tests.
    pub start: SurveyStart,
    /// Lines and crosshatch: lines skipped between one pass and the next, for wider turns (flown
    /// later); 0 = flown in order.
    pub skip: u32,
    /// Sector search: passes through the center, an odd number (3 = the standard three triangles).
    pub sectors: u32,
    pub rings: RingOrder,
    pub turn: RingTurn,
    /// Sector and square searches: the speed flown (m/s), set with DO_CHANGE_SPEED at the first
    /// waypoint; 0 = the vehicle's own.
    pub speed: f64,
    /// Sector and square searches: how fast the center drifts from when the search starts (m/s);
    /// 0 = it doesn't. Along a line it drifts along the line, else toward `drift_dir`.
    pub drift_speed: f64,
    /// Degrees true the center drifts toward.
    pub drift_dir: f64,
    /// Sector and square searches: while they drift, the first leg goes where the drift
    /// does, not along `angle` (why: docs/search-patterns.md). Missing: false, as in files from before it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub angle_follows_drift: bool,
    /// Lines and crosshatch over an area: they drift too, by the three above. Its own switch, since a
    /// file from before it can have a drift that its lines are not to follow.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lines_drift: bool,
    /// Waypoint altitude (m) in `frame`. Contour: above the ground, always.
    pub alt: f64,
    /// MAV_FRAME of the waypoints: 3 relative, 0 absolute, 10 terrain.
    pub frame: u8,
    /// DO_SET_CAM_TRIGG_DIST distance (m) for the survey; 0 = no camera commands.
    pub cam_dist: f64,
    /// Racetrack, figure 8: times round; -1 = forever and 0 = no DO_JUMP (once round), as a DO_JUMP's
    /// repeat.
    pub laps: i32,
    /// Racetrack, figure 8, and a plane's loops, rings and spirals: flown into on a tangent, its
    /// first waypoint where the leg from the waypoint
    /// before touches the first loiter's circle going its way round.
    pub tangent_entry: bool,
    /// A plane's loops, rings and spirals over a circle, and turns between lines are LOITER_TURNS;
    /// false (the default): waypoints, as for other vehicles.
    pub loiter_turns: bool,
    /// The tightest of those turns (m): rings under it are waypoints, lines closer than two of it
    /// get a teardrop turn. 0 = the plane's WP_LOITER_RAD.
    pub turn_radius: f64,
}

impl Default for SurveySettings {
    /// As the UI's `defaultSettings(100, 3)` (mission/survey.ts).
    fn default() -> Self {
        SurveySettings {
            pattern: SurveyPattern::Lines,
            spacing: 30.0,
            angle: 0.0,
            overshoot: 0.0,
            margin: 0.0,
            start: SurveyStart::Auto,
            skip: 0,
            sectors: 3,
            rings: RingOrder::Inward,
            turn: RingTurn::Cw,
            speed: 0.0,
            drift_speed: 0.0,
            drift_dir: 0.0,
            angle_follows_drift: false,
            lines_drift: false,
            alt: 100.0,
            frame: 3,
            cam_dist: 0.0,
            laps: 1,
            tangent_entry: false,
            loiter_turns: false,
            turn_radius: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SurveyPattern {
    /// Lawnmower lines.
    #[default]
    Lines,
    /// Lines, then lines at 90°.
    Crosshatch,
    /// Diagonal legs from side to side, one waypoint per turn (a sawtooth).
    Zigzag,
    /// Rings inside the boundary.
    Concentric,
    /// One continuous path winding in from the boundary (or out to it), no closed rings.
    Spiral,
    /// Passes through the area's center at even angles, joined along its edge (sector search).
    Sector,
    /// From the area's center in legs of 1, 1, 2, 2, 3, 3… spacings with 90° turns (expanding square
    /// search), as far as the area reaches.
    Square,
    /// Along a line only: circles across the strip, one after the other along it.
    Loops,
    /// Along a line only: a half-turn loiter at each end (centered on it, half the strip's width
    /// across), joined by straight legs on their tangents, lapped with DO_JUMP.
    Racetrack,
    /// Along a line only: a racetrack whose loiters turn opposite ways, so its legs cross in the
    /// middle (the circles' inner tangents), between the line's two ends.
    Figure8,
    /// Round a mountain along its contours, from the top down (contour search).
    Contour,
}

/// Concentric rings and spiral: flown from the boundary in, or from the middle out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RingOrder {
    #[default]
    Inward,
    Outward,
}

/// Direction around each ring (or around the center, for a sector or square search), as seen on the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RingTurn {
    #[default]
    Cw,
    Ccw,
}

/// Where a survey's lines start: stored as `"auto"` or a corner number 0-3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SurveyStart {
    #[default]
    Auto,
    /// A corner of the grid, 0-3 (the UI's `lineCorners`).
    Corner(u8),
}

impl Serialize for SurveyStart {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            SurveyStart::Auto => s.serialize_str("auto"),
            SurveyStart::Corner(c) => s.serialize_u8(*c),
        }
    }
}

impl<'de> Deserialize<'de> for SurveyStart {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match serde_json::Value::deserialize(d)? {
            serde_json::Value::String(s) if s == "auto" => Ok(SurveyStart::Auto),
            serde_json::Value::Number(n) => match n.as_u64() {
                Some(c @ 0..=3) => Ok(SurveyStart::Corner(c as u8)),
                _ => Err(serde::de::Error::custom(format!("survey start {n}: not a corner 0-3"))),
            },
            v => Err(serde::de::Error::custom(format!("survey start {v}: not \"auto\" or a corner 0-3"))),
        }
    }
}

/// Shapes from a KML / KMZ file, drawn on the maps for reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapOverlay {
    pub id: u32,
    pub name: String,
    /// The file it was loaded from (a label only: the shapes are kept here).
    pub file: String,
    /// CSS color of its lines.
    pub color: String,
    pub visible: bool,
    pub shapes: Vec<Shape>,
}

/// The header every `.mission` file starts with, around the plan.
#[derive(Serialize)]
struct Envelope<'a> {
    format: &'a str,
    version: u32,
    /// What wrote it ("MCS 0.5.0"), to help with a bad file.
    generator: &'a str,
    #[serde(flatten)]
    plan: &'a PlanFile,
}

/// The header alone, read first, so a file of another version is refused by what it says it is.
#[derive(Deserialize)]
struct Header {
    format: Option<String>,
    version: Option<serde_json::Value>,
    generator: Option<String>,
}

/// A `.mission` file's text (the caller reads the file: this crate does no I/O), and what in it this
/// build doesn't know. If there is any, the file must not be written over ([`has_more`]).
pub fn open(text: &str) -> Result<(PlanFile, Unknown), String> {
    let text = without_bom(text);
    let mut value: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("not a .mission file: {e}"))?;
    let header = Header::deserialize(&value).map_err(|_| "not a .mission file".to_string())?;
    if header.format.as_deref() != Some(FORMAT) {
        return Err("not a .mission file".into());
    }
    let by = header.generator.as_ref().map(|g| format!(" (written by {g})")).unwrap_or_default();
    match header.version.as_ref().and_then(|v| v.as_u64()) {
        Some(v) if v == VERSION as u64 => {}
        Some(v) if v > VERSION as u64 => {
            return Err(format!(
                ".mission file version {v}{by}: this MCS reads version {VERSION}; update MCS to open it"
            ));
        }
        _ => return Err(format!(".mission file without a version number{by}")),
    }
    let mut unknown = Unknown {
        by: header.generator,
        ..Default::default()
    };
    if let Some(all) = value.as_object_mut() {
        ["format", "version", "generator"].iter().for_each(|h| _ = all.remove(*h));
    }
    newer::leave_out(&mut value, &mut unknown);
    let plan = PlanFile::deserialize(&value).map_err(|e| format!("damaged .mission file: {e}"))?;
    let read = serde_json::to_value(&plan).map_err(|e| e.to_string())?;
    newer::unread("", &value, &read, &mut unknown.fields);
    Ok((plan, unknown))
}

/// [`open`] for a file that is only looked at: what this build doesn't know isn't said.
pub fn parse(text: &str) -> Result<PlanFile, String> {
    open(text).map(|(plan, _)| plan)
}

fn without_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// Whether a file has something this build can't read, which writing over it would lose. Of its bytes:
/// one that isn't quite text may have more in it too.
pub fn has_more(file: impl AsRef<[u8]>) -> bool {
    let text = String::from_utf8_lossy(file.as_ref());
    let text = without_bom(&text);
    match open(text) {
        Ok((_, unknown)) => !unknown.is_empty(),
        Err(_) => serde_json::from_str::<Header>(text)
            .is_ok_and(|h| h.format.as_deref() == Some(FORMAT) && h.version.and_then(|v| v.as_u64()).is_some_and(|v| v > VERSION as u64)),
    }
}

/// What a plan file the user opened turned out to be (`parse_any`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LoadedFile {
    /// A `.mission` file: the whole plan, and what of it this build doesn't know.
    Plan { plan: PlanFile, unknown: Unknown },
    /// A `.waypoints` (QGC WPL 110) file, whatever its extension (Mission Planner saves missions,
    /// fences and rally points alike in it): one or more of the lists.
    Waypoints { mission: crate::Mission },
    /// A QGroundControl `.plan` file: the whole plan, and what couldn't be brought over.
    Qgc { plan: PlanFile, warnings: Vec<String> },
    /// A flight log (DataFlash `.bin`, telemetry `.tlog`): the lists it holds, in one (each item
    /// goes to its list by command, as a `.waypoints` file's), and what to know about them.
    Log { mission: crate::Mission, warnings: Vec<String> },
}

/// A file format the plan can be exported to (besides `.waypoints`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    /// QGroundControl `.plan`.
    Qgc,
    /// Google Earth `.kml`.
    Kml,
}

/// The plan as a file of `format`, and what that format couldn't hold. `name` is the plan's
/// title in formats that have one; `vehicle` says what a `.plan` file is for.
pub fn export(plan: &PlanFile, format: ExportFormat, name: &str, vehicle: crate::qgcplan::QgcVehicle) -> (String, Vec<String>) {
    match format {
        ExportFormat::Qgc => crate::qgcplan::write(plan, vehicle),
        ExportFormat::Kml => {
            let mut warn = Vec::new();
            if !plan.overlays.is_empty() {
                warn.push("Map overlays aren't in the .kml file: they came from KML files already.".into());
            }
            if !plan.gcs.points.is_empty() {
                warn.push("Ground stations (Antenna LOS) aren't in the .kml file.".into());
            }
            if !plan.runways.is_empty() {
                warn.push("Runways aren't in the .kml file.".into());
            }
            (crate::kml::write(plan, name), warn)
        }
    }
}

/// A file opened as a plan, told apart by its contents (not its name): JSON is a `.mission` or a
/// QGroundControl `.plan` file (`"fileType": "Plan"`), anything else is read as `.waypoints`.
pub fn parse_any(text: &str) -> Result<LoadedFile, String> {
    let text = without_bom(text);
    if text.trim_start().starts_with('{') {
        if serde_json::from_str::<serde_json::Value>(text).is_ok_and(|v| crate::qgcplan::is_qgc_plan(&v)) {
            return crate::qgcplan::parse(text).map(|(plan, warnings)| LoadedFile::Qgc { plan, warnings });
        }
        open(text).map(|(plan, unknown)| LoadedFile::Plan { plan, unknown })
    } else {
        crate::wpfile::parse(text).map(|mission| LoadedFile::Waypoints { mission })
    }
}

/// The text of a `.mission` file for `plan`; `generator` says what wrote it ("MCS 0.5.0").
/// Err: never an empty text, which would take the place of a file.
pub fn write(plan: &PlanFile, generator: &str) -> Result<String, String> {
    let env = Envelope {
        format: FORMAT,
        version: VERSION,
        generator,
        plan,
    };
    let mut text = serde_json::to_string_pretty(&env).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wpfile;

    fn wp(command: u16, frame: u8, p1: f64, x: f64, y: f64, z: f64) -> MissionItem {
        MissionItem {
            command,
            frame,
            param1: p1,
            param2: 0.0,
            param3: 0.0,
            param4: 0.0,
            x,
            y,
            z,
            autocontinue: true,
        }
    }

    fn sample() -> PlanFile {
        PlanFile {
            name: "Field 3".into(),
            notes: String::new(),
            home: Some(PlanRow {
                item: MissionItem::home(-35.3632621, 149.1652374, 584.0),
                locks: vec![LockAttr::Bearing],
                ..PlanRow::plain(MissionItem::home(-35.3632621, 149.1652374, 584.0))
            }),
            mission: vec![
                PlanRow::plain(wp(22, 3, 15.0, 0.0, 0.0, 50.0)),
                PlanRow {
                    locks: vec![LockAttr::Alt, LockAttr::Pos],
                    survey: Some(1),
                    ..PlanRow::plain(wp(16, 3, 0.0, -35.36, 149.16, 100.0))
                },
            ],
            fence: (0..3)
                .map(|i| PlanRow::plain(wp(5001, 0, 3.0, -35.36 + i as f64 * 0.001, 149.16, 0.0)))
                .collect(),
            rally: vec![PlanRow::plain(wp(5100, 3, 0.0, -35.37, 149.17, 80.0))],
            surveys: vec![Survey {
                id: 1,
                name: "Survey 1".into(),
                area: vec![[-35.36, 149.16], [-35.361, 149.16], [-35.361, 149.161]],
                circle: None,
                contour: None,
                line: None,
                settings: SurveySettings {
                    pattern: SurveyPattern::Concentric,
                    start: SurveyStart::Corner(2),
                    ..Default::default()
                },
                hidden: false,
            }],
            overlays: vec![MapOverlay {
                id: 1,
                name: "Boundary".into(),
                file: "field3.kml".into(),
                color: "#00e5ff".into(),
                visible: true,
                shapes: vec![
                    Shape::Line {
                        name: "edge".into(),
                        points: vec![[-35.0, 149.0], [-35.1, 149.1]],
                        alts: vec![],
                        altitude_mode: Default::default(),
                    },
                    Shape::Point {
                        name: "gate".into(),
                        lat: -35.0,
                        lon: 149.0,
                        alt: 10.0,
                        altitude_mode: Default::default(),
                    },
                ],
            }],
            gcs: GroundStations {
                home: false,
                home_height: 2.0,
                points: vec![GcsPoint {
                    id: 1,
                    name: "Ridge".into(),
                    lat: -35.35,
                    lon: 149.17,
                    height: 3.5,
                    color: "#a44fd8".into(),
                    enabled: true,
                    hidden: false,
                }],
                criterion: LosCriterion::F900,
                cruise: Some(22.0),
                ..Default::default()
            },
            runways: vec![],
        }
    }

    #[test]
    fn round_trips() {
        let p = sample();
        assert_eq!(parse(&write(&p, "MCS test").unwrap()).unwrap(), p);
        assert_eq!(parse(&write(&PlanFile::default(), "MCS test").unwrap()).unwrap(), PlanFile::default());
    }

    #[test]
    fn the_v1_fixture_reads_as_written() {
        // It stays as it is: a new field isn't written while it has its default, or every new file
        // would look to an older MCS as if it lost something.
        let text = include_str!("../tests/fixtures/v1.mission");
        assert_eq!(parse(text).unwrap(), sample());
        assert_eq!(write(&sample(), "MCS test").unwrap(), text.replace("\r\n", "\n"));
    }

    /// Everything in `old` that `new` lacks or has another value for, by its path.
    fn lost(old: &serde_json::Value, new: &serde_json::Value, path: &str, out: &mut Vec<String>) {
        use serde_json::Value::{Array, Object};
        match (old, new) {
            (Object(a), Object(b)) => {
                for (k, v) in a {
                    lost(v, b.get(k).unwrap_or(&serde_json::Value::Null), &format!("{path}/{k}"), out);
                }
            }
            (Array(a), Array(b)) if a.len() == b.len() => {
                for (i, (v, w)) in a.iter().zip(b).enumerate() {
                    lost(v, w, &format!("{path}/{i}"), out);
                }
            }
            _ if old == new => {}
            _ => out.push(format!("{path}: {old} became {new}")),
        }
    }

    #[test]
    fn files_of_every_release_open_with_nothing_lost() {
        // If this fails, the change breaks files people have: change it, never the fixture.
        for (release, text) in [
            ("0.6.0", include_str!("../tests/fixtures/released/0.6.0.mission")),
            ("0.8.0", include_str!("../tests/fixtures/released/0.8.0.mission")),
            ("0.10.0", include_str!("../tests/fixtures/released/0.10.0.mission")),
            ("0.11.0", include_str!("../tests/fixtures/released/0.11.0.mission")),
            ("0.11.1", include_str!("../tests/fixtures/released/0.11.1-everything.mission")),
        ] {
            let plan = parse(text).unwrap_or_else(|e| panic!("{release}: {e}"));
            let old: serde_json::Value = serde_json::from_str(text).unwrap();
            let new = serde_json::from_str(&write(&plan, old["generator"].as_str().unwrap()).unwrap()).unwrap();
            let mut out = Vec::new();
            lost(&old, &new, "", &mut out);
            assert!(out.is_empty(), "{release}: {out:#?}");
        }
    }

    #[test]
    fn a_survey_saved_before_skip_and_sectors_opens_with_their_defaults() {
        let text = include_str!("../tests/fixtures/v1.mission").replace("\r\n", "\n");
        let old = text
            .replace("        \"skip\": 0,\n        \"sectors\": 3,\n", "")
            .replace("        \"speed\": 0.0,\n        \"driftSpeed\": 0.0,\n        \"driftDir\": 0.0,\n", "")
            .replace(
                ",\n        \"laps\": 1,\n        \"tangentEntry\": false,\n        \"loiterTurns\": false,\n        \"turnRadius\": 0.0\n",
                "\n",
            );
        assert!(!old.contains("sectors") && !old.contains("drift") && !old.contains("laps") && !old.contains("tangentEntry") && !old.contains("loiterTurns"));
        assert_ne!(old, text);
        assert_eq!(parse(&old).unwrap(), sample());
    }

    #[test]
    fn a_runway_and_the_row_held_on_its_approach_are_kept() {
        let mut plan = sample();
        plan.runways = vec![Runway {
            id: 3,
            name: "RWY 1".into(),
            lat: -35.36,
            lon: 149.16,
            end_lat: -35.36,
            end_lon: 149.17,
            approach: RunwayApproach {
                angle: Some(3.0),
                aim: None,
                height: Some(15.0),
                height_frame: Some(10),
                ground: Some(584.0),
            },
            far: Some(RunwayApproach {
                angle: Some(4.5),
                aim: Some(RunwayAim::Third),
                ..Default::default()
            }),
            hidden: true,
        }];
        plan.mission[1].runway = Some(3);
        assert_eq!(parse(&write(&plan, "MCS test").unwrap()).unwrap(), plan);
    }

    #[test]
    fn a_runway_with_only_the_approach_to_its_threshold_opens() {
        let text = r#"{"id":1,"name":"RWY 1","lat":40.0,"lon":-87.0,"endLat":40.0,"endLon":-86.9,"angle":3.0,"heightFrame":0}"#;
        let r: Runway = serde_json::from_str(text).unwrap();
        assert_eq!(
            (r.approach.angle, r.approach.height_frame, r.approach.aim, r.far.as_ref()),
            (Some(3.0), Some(0), None, None)
        );
        assert_eq!(serde_json::to_string(&r).unwrap(), text);
    }

    #[test]
    fn a_circular_survey_keeps_its_center_and_radius() {
        let mut plan = sample();
        plan.surveys[0].circle = Some(SurveyCircle {
            lat: -35.36,
            lon: 149.16,
            radius: 250.0,
        });
        assert_eq!(parse(&write(&plan, "MCS test").unwrap()).unwrap(), plan);
    }

    #[test]
    fn a_survey_along_a_line_keeps_the_line_and_its_drift() {
        let mut plan = sample();
        plan.surveys[0].line = Some(SurveyLine {
            points: vec![[-35.36, 149.16], [-35.37, 149.17]],
            width: 120.0,
        });
        plan.surveys[0].settings.pattern = SurveyPattern::Sector;
        plan.surveys[0].settings.speed = 12.0;
        plan.surveys[0].settings.drift_speed = 1.5;
        plan.surveys[0].settings.drift_dir = 90.0;
        assert!(!write(&plan, "MCS test").unwrap().contains("angleFollowsDrift"), "only where it is on");
        plan.surveys[0].settings.angle_follows_drift = true;
        assert_eq!(parse(&write(&plan, "MCS test").unwrap()).unwrap(), plan);
    }

    #[test]
    fn a_contour_search_keeps_its_path_and_lines_their_drift() {
        let mut plan = sample();
        let plain = write(&plan, "MCS test").unwrap();
        assert!(!plain.contains("contour") && !plain.contains("linesDrift"), "only where they are used");
        let v = &mut plan.surveys[0];
        v.settings.lines_drift = true;
        v.contour = Some(SurveyContour {
            points: vec![[-35.36, 149.16, 812.5], [-35.37, 149.17, 812.5]],
            circuits: 1,
            area: v.area.clone(),
            spacing: 30.0,
            margin: 0.0,
            alt: 100.0,
            turn: RingTurn::Ccw,
        });
        let (read, unknown) = open(&write(&plan, "MCS test").unwrap()).unwrap();
        assert!(read == plan && unknown.is_empty());
    }

    #[test]
    fn a_tangent_entry_keeps_its_loiter_and_waypoint_flags() {
        let mut plan = sample();
        plan.mission.push(PlanRow {
            entry_point: true,
            ..PlanRow::plain(wp(16, 3, 0.0, -35.362, 149.16, 100.0))
        });
        plan.mission.push(PlanRow {
            tangent_entry: true,
            ..PlanRow::plain(wp(18, 3, 0.5, -35.363, 149.16, 100.0))
        });
        let text = write(&plan, "MCS test").unwrap();
        assert!(text.contains("\"tangentEntry\": true") && text.contains("\"entryPoint\": true"), "{text}");
        assert_eq!(parse(&text).unwrap(), plan);
    }

    #[test]
    fn a_racetrack_keeps_its_laps() {
        let mut plan = sample();
        plan.surveys[0].settings.pattern = SurveyPattern::Racetrack;
        plan.surveys[0].settings.laps = -1;
        plan.surveys[0].settings.tangent_entry = true;
        assert_eq!(parse(&write(&plan, "MCS test").unwrap()).unwrap(), plan);
    }

    #[test]
    fn waypoints_survive_a_trip_through_a_mission_file() {
        let text = "QGC WPL 110\n\
            0\t1\t0\t16\t0\t0\t0\t0\t-35.363262\t149.165237\t584.000000\t1\n\
            1\t0\t3\t22\t15.000000\t0.000000\t0.000000\t0.000000\t0.000000\t0.000000\t50.000000\t1\n\
            2\t0\t3\t16\t0.000000\t0.000000\t0.000000\t0.000000\t-35.360000\t149.160000\t100.000000\t1\n";
        let m = wpfile::parse(text).unwrap();
        let plan = PlanFile {
            home: m.home.clone().map(PlanRow::plain),
            mission: m.items.iter().cloned().map(PlanRow::plain).collect(),
            ..Default::default()
        };
        let back = parse(&write(&plan, "MCS test").unwrap()).unwrap();
        let m2 = crate::Mission {
            home: back.home.map(|r| r.item),
            items: back.mission.into_iter().map(|r| r.item).collect(),
        };
        assert_eq!(wpfile::write(&m2), wpfile::write(&m));
    }

    #[test]
    fn empty_editor_state_is_left_out() {
        let text = write(
            &PlanFile {
                rally: vec![PlanRow::plain(wp(5100, 3, 0.0, 1.0, 2.0, 3.0))],
                ..Default::default()
            },
            "MCS test",
        )
        .unwrap();
        assert!(!text.contains("locks") && !text.contains("survey\""), "{text}");
    }

    #[test]
    fn refuses_what_is_not_a_mission_file() {
        assert_eq!(parse("QGC WPL 110\n").unwrap_err().split(':').next(), Some("not a .mission file"));
        assert_eq!(parse("{\"fileType\":\"Plan\"}").unwrap_err(), "not a .mission file");
        assert_eq!(parse("[1,2]").unwrap_err(), "not a .mission file");
    }

    #[test]
    fn survey_patterns_are_stored_by_name() {
        for (p, name) in [
            (SurveyPattern::Lines, "\"lines\""),
            (SurveyPattern::Crosshatch, "\"crosshatch\""),
            (SurveyPattern::Zigzag, "\"zigzag\""),
            (SurveyPattern::Concentric, "\"concentric\""),
            (SurveyPattern::Spiral, "\"spiral\""),
            (SurveyPattern::Sector, "\"sector\""),
            (SurveyPattern::Square, "\"square\""),
            (SurveyPattern::Loops, "\"loops\""),
            (SurveyPattern::Racetrack, "\"racetrack\""),
            (SurveyPattern::Figure8, "\"figure8\""),
            (SurveyPattern::Contour, "\"contour\""),
        ] {
            assert_eq!(serde_json::to_string(&p).unwrap(), name);
            assert_eq!(serde_json::from_str::<SurveyPattern>(name).unwrap(), p);
        }
    }

    #[test]
    fn refuses_another_version_saying_which() {
        let e = parse("{\"format\":\"mcs-mission\",\"version\":2,\"generator\":\"MCS 0.9.0\"}").unwrap_err();
        assert!(e.starts_with(".mission file version 2 (written by MCS 0.9.0): this MCS reads version 1"), "{e}");
        assert!(parse("{\"format\":\"mcs-mission\"}").unwrap_err().contains("without a version"));
    }

    #[test]
    fn ignores_unknown_fields_and_fills_missing_ones() {
        let p = parse("{\"format\":\"mcs-mission\",\"version\":1,\"fromTheFuture\":true,\"rally\":[{\"command\":5100,\"frame\":3,\"param1\":0,\"param2\":0,\"param3\":0,\"param4\":0,\"x\":1,\"y\":2,\"z\":3,\"autocontinue\":true,\"tag\":7}],\"surveys\":[{\"id\":4,\"name\":\"S\",\"area\":[]}]}").unwrap();
        assert_eq!(p.rally.len(), 1);
        assert_eq!(p.surveys[0].settings, SurveySettings::default());
        assert!(p.mission.is_empty() && p.home.is_none());
    }

    #[test]
    fn a_file_without_ground_stations_has_home_as_its_one() {
        // Written before plans had ground stations: Antenna LOS checks from home, as it did then.
        let p = parse("{\"format\":\"mcs-mission\",\"version\":1}").unwrap();
        assert_eq!(p.gcs, GroundStations::default());
        assert!(p.gcs.home && p.gcs.points.is_empty() && p.gcs.criterion == LosCriterion::Geometric);
        // A partial section takes the defaults for what it lacks.
        let p = parse("{\"format\":\"mcs-mission\",\"version\":1,\"gcs\":{\"criterion\":\"f2400\"}}").unwrap();
        assert_eq!(
            p.gcs,
            GroundStations {
                criterion: LosCriterion::F2400,
                ..Default::default()
            }
        );
    }

    #[test]
    fn ground_stations_are_warned_about_where_a_format_has_none() {
        const PLANE: crate::qgcplan::QgcVehicle = crate::qgcplan::QgcVehicle {
            family: crate::qgcplan::QgcFamily::Plane,
            px4: false,
        };
        let p = sample();
        for format in [ExportFormat::Qgc, ExportFormat::Kml] {
            let (_, warn) = export(&p, format, "x", PLANE);
            assert!(warn.iter().any(|w| w.starts_with("Ground stations")), "{format:?}: {warn:?}");
        }
        let (_, warn) = export(&PlanFile::default(), ExportFormat::Qgc, "x", PLANE);
        assert!(!warn.iter().any(|w| w.starts_with("Ground stations")), "{warn:?}");
    }

    #[test]
    fn opened_files_are_told_apart_by_contents() {
        let plan = write(&sample(), "MCS test").unwrap();
        let read = LoadedFile::Plan {
            plan: sample(),
            unknown: Unknown {
                by: Some("MCS test".into()),
                ..Default::default()
            },
        };
        assert_eq!(parse_any(&plan).unwrap(), read);
        assert_eq!(parse_any(&format!("\u{feff}  {plan}")).unwrap(), read);
        let wpl = "QGC WPL 110\n0\t1\t0\t16\t0\t0\t0\t0\t1.0\t2.0\t3.0\t1\n";
        assert!(matches!(parse_any(wpl).unwrap(), LoadedFile::Waypoints { mission } if mission.home.is_some()));
        assert!(matches!(parse_any("{\"fileType\":\"Plan\"}").unwrap(), LoadedFile::Qgc { plan, .. } if plan == PlanFile::default()));
        assert!(parse_any("{\"fileType\":\"Other\"}").unwrap_err().contains("not a .mission file"));
        assert!(parse_any("hello").unwrap_err().contains(".waypoints"));
    }

    #[test]
    fn an_unset_parameter_survives_as_nan() {
        let mut it = wp(22, 3, 15.0, 0.0, 0.0, 50.0);
        it.param4 = f64::NAN;
        let text = write(
            &PlanFile {
                mission: vec![PlanRow::plain(it)],
                ..Default::default()
            },
            "MCS test",
        )
        .unwrap();
        assert!(text.contains("\"param4\": null"), "{text}");
        assert!(parse(&text).unwrap().mission[0].item.param4.is_nan());
    }

    #[test]
    fn survey_start_is_auto_or_a_corner() {
        let rt = |s: SurveyStart| serde_json::from_value::<SurveyStart>(serde_json::to_value(s).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(SurveyStart::Auto).unwrap(), serde_json::json!("auto"));
        assert_eq!(serde_json::to_value(SurveyStart::Corner(3)).unwrap(), serde_json::json!(3));
        for s in [SurveyStart::Auto, SurveyStart::Corner(0), SurveyStart::Corner(3)] {
            assert_eq!(rt(s), s);
        }
    }

    #[test]
    fn survey_start_refuses_anything_else() {
        for bad in [
            serde_json::json!(4),
            serde_json::json!(-1),
            serde_json::json!(1.5),
            serde_json::json!("corner"),
            serde_json::json!(null),
        ] {
            assert!(serde_json::from_value::<SurveyStart>(bad.clone()).is_err(), "{bad}");
        }
    }
}
