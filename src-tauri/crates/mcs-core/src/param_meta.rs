//! Parameter documentation (display name, description, units, range, options, bitmask…) for
//! ArduPilot vehicles. MCS does not ship this data; it reads it from:
//!   1. ArduPilot's own file (autotest.ardupilot.org/Parameters/<Vehicle>/apm.pdef.xml), downloaded
//!      when online and cached in `%LOCALAPPDATA%\MCS\params\` (refreshed after a week);
//!   2. an older cached copy, if the download fails;
//!   3. Mission Planner's installed copy (ParameterMetaData.xml / ParameterMetaDataBackup.xml), so
//!      air-gapped PCs with Mission Planner still get descriptions.
//! Both XML formats are parsed here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

use crate::modes::Firmware;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ParamMeta {
    pub display_name: String,
    pub description: String,
    pub units: String,
    /// Inclusive limits, if documented.
    pub range: Option<(f64, f64)>,
    pub increment: Option<f64>,
    /// Allowed values and their labels (shown as a drop-down).
    pub values: Vec<(f64, String)>,
    /// Bit number → label (shown as check boxes).
    pub bitmask: Vec<(u32, String)>,
    pub read_only: bool,
    pub reboot_required: bool,
    /// "Standard" or "Advanced".
    pub user: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct MetaSet {
    /// Where the descriptions came from, for the UI ("ArduPilot (downloaded 2026-11-30)").
    pub source: String,
    pub params: HashMap<String, ParamMeta>,
}

const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

/// ArduPilot's name for the vehicle in apm.pdef.xml / autotest URLs.
fn pdef_vehicle(fw: Firmware) -> Option<&'static str> {
    match fw {
        Firmware::ArduPlane => Some("ArduPlane"),
        Firmware::ArduCopter => Some("ArduCopter"),
        Firmware::ArduRover => Some("Rover"),
        Firmware::ArduSub => Some("ArduSub"),
        _ => None,
    }
}

/// Mission Planner's section names for the vehicle.
fn mp_sections(fw: Firmware) -> &'static [&'static str] {
    match fw {
        Firmware::ArduPlane => &["ArduPlane"],
        Firmware::ArduCopter => &["ArduCopter2", "ArduCopter"],
        Firmware::ArduRover => &["ArduRover", "APMrover2", "Rover"],
        Firmware::ArduSub => &["ArduSub"],
        _ => &[],
    }
}

pub fn default_cache_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("MCS")
        .join("params")
}

fn mission_planner_files() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        v.push(PathBuf::from(profile).join("Documents").join("Mission Planner").join("ParameterMetaData.xml"));
    }
    for pf in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(dir) = std::env::var_os(pf) {
            let mp = PathBuf::from(dir).join("Mission Planner");
            v.push(mp.join("ParameterMetaData.xml"));
            v.push(mp.join("ParameterMetaDataBackup.xml"));
        }
    }
    v
}

fn modified_date(path: &Path) -> String {
    let Ok(t) = std::fs::metadata(path).and_then(|m| m.modified()) else { return String::new() };
    let secs = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = secs / 86_400 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// Load documentation for a vehicle (blocking: may download ~3 MB). `online` = try the internet.
pub fn load(fw: Firmware, cache_dir: &Path, online: bool) -> Result<MetaSet, String> {
    let Some(vehicle) = pdef_vehicle(fw) else {
        return Err("parameter descriptions are only available for ArduPilot vehicles".into());
    };
    let cached = cache_dir.join(format!("{vehicle}.apm.pdef.xml"));
    let fresh = std::fs::metadata(&cached)
        .and_then(|m| m.modified())
        .map(|t| t.elapsed().map(|e| e < MAX_AGE).unwrap_or(true))
        .unwrap_or(false);

    if online && !fresh {
        match download(vehicle, &cached) {
            Ok(()) => {}
            Err(e) => log::info!("parameter descriptions download failed: {e}"),
        }
    }
    if let Ok(text) = std::fs::read_to_string(&cached) {
        if let Ok(params) = parse_pdef(&text, vehicle) {
            if !params.is_empty() {
                return Ok(MetaSet { source: format!("ArduPilot ({})", modified_date(&cached)), params });
            }
        }
    }
    for path in mission_planner_files() {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        if let Ok(params) = parse_mission_planner(&text, mp_sections(fw)) {
            if !params.is_empty() {
                return Ok(MetaSet { source: format!("Mission Planner ({})", modified_date(&path)), params });
            }
        }
    }
    Err("no parameter descriptions available (offline, and no Mission Planner installed)".into())
}

fn download(vehicle: &str, to: &Path) -> Result<(), String> {
    let url = format!("https://autotest.ardupilot.org/Parameters/{vehicle}/apm.pdef.xml");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .into();
    let text = agent
        .get(&url)
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    // Only keep a file that parses (a captive portal page must not replace a good cache).
    if parse_pdef(&text, vehicle).map(|p| p.is_empty()).unwrap_or(true) {
        return Err("downloaded file has no parameters".into());
    }
    std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
    let tmp = to.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, to).map_err(|e| e.to_string())
}

/// "0:Disabled,1:Enabled" (Mission Planner's Values / both formats' Bitmask field).
fn parse_pairs(s: &str) -> Vec<(f64, String)> {
    s.split(',')
        .filter_map(|item| {
            let (k, v) = item.split_once(':')?;
            Some((k.trim().parse().ok()?, v.trim().to_string()))
        })
        .collect()
}

fn parse_range(s: &str) -> Option<(f64, f64)> {
    let mut it = s.split_whitespace().filter_map(|x| x.parse::<f64>().ok());
    Some((it.next()?, it.next()?))
}

fn is_true(s: &str) -> bool {
    s.trim().eq_ignore_ascii_case("true")
}

/// ArduPilot's apm.pdef.xml: <paramfile><vehicles><parameters name="ArduPlane"><param
/// name="ArduPlane:X" humanName documentation user><field name="Range">…</field><values>…
/// plus <libraries><parameters name="SERVO"><param name="SERVO1_FUNCTION" …>.
pub fn parse_pdef(text: &str, vehicle: &str) -> Result<HashMap<String, ParamMeta>, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| e.to_string())?;
    let mut out = HashMap::new();
    for group in doc.descendants().filter(|n| n.has_tag_name("parameters")) {
        let in_vehicles = group.parent().is_some_and(|p| p.has_tag_name("vehicles"));
        if in_vehicles && group.attribute("name") != Some(vehicle) {
            continue; // another vehicle's section
        }
        for p in group.children().filter(|n| n.has_tag_name("param")) {
            let Some(full) = p.attribute("name") else { continue };
            let name = full.rsplit(':').next().unwrap_or(full).to_string();
            let mut m = ParamMeta {
                display_name: p.attribute("humanName").unwrap_or("").to_string(),
                description: p.attribute("documentation").unwrap_or("").to_string(),
                user: p.attribute("user").unwrap_or("").to_string(),
                ..Default::default()
            };
            for c in p.children().filter(|c| c.is_element()) {
                let text = c.text().unwrap_or("").trim();
                match (c.tag_name().name(), c.attribute("name")) {
                    ("field", Some("Range")) => m.range = parse_range(text),
                    ("field", Some("Units")) => m.units = text.to_string(),
                    ("field", Some("Increment")) => m.increment = text.parse().ok(),
                    ("field", Some("ReadOnly")) => m.read_only = is_true(text),
                    ("field", Some("RebootRequired")) => m.reboot_required = is_true(text),
                    ("field", Some("Bitmask")) if m.bitmask.is_empty() => {
                        m.bitmask = parse_pairs(text).into_iter().map(|(k, v)| (k as u32, v)).collect();
                    }
                    ("values", _) => {
                        m.values = c
                            .children()
                            .filter(|v| v.has_tag_name("value"))
                            .filter_map(|v| Some((v.attribute("code")?.parse().ok()?, v.text().unwrap_or("").trim().to_string())))
                            .collect();
                    }
                    ("bitmask", _) => {
                        m.bitmask = c
                            .children()
                            .filter(|b| b.has_tag_name("bit"))
                            .filter_map(|b| Some((b.attribute("code")?.parse().ok()?, b.text().unwrap_or("").trim().to_string())))
                            .collect();
                    }
                    _ => {}
                }
            }
            out.insert(name, m);
        }
    }
    Ok(out)
}

/// Mission Planner's ParameterMetaData XML: <Params><ArduPlane><NAME><DisplayName/><Description/>
/// <Range>a b</Range><Values>0:Off,1:On</Values><Bitmask>0:A,1:B</Bitmask>…</NAME>…
pub fn parse_mission_planner(text: &str, sections: &[&str]) -> Result<HashMap<String, ParamMeta>, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    let Some(section) = sections
        .iter()
        .find_map(|s| root.children().find(|n| n.is_element() && n.tag_name().name() == *s))
    else {
        return Ok(HashMap::new());
    };
    let mut out = HashMap::new();
    for p in section.children().filter(|n| n.is_element()) {
        let mut m = ParamMeta::default();
        for c in p.children().filter(|c| c.is_element()) {
            let text = c.text().unwrap_or("").trim();
            match c.tag_name().name() {
                "DisplayName" => m.display_name = text.to_string(),
                "Description" => m.description = text.to_string(),
                "Units" => m.units = text.to_string(),
                "Range" => m.range = parse_range(text),
                "Increment" => m.increment = text.parse().ok(),
                "Values" => m.values = parse_pairs(text),
                "Bitmask" => m.bitmask = parse_pairs(text).into_iter().map(|(k, v)| (k as u32, v)).collect(),
                "ReadOnly" => m.read_only = is_true(text),
                "RebootRequired" => m.reboot_required = is_true(text),
                "User" => m.user = text.to_string(),
                _ => {}
            }
        }
        out.insert(p.tag_name().name().to_string(), m);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PDEF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<paramfile>
  <vehicles>
    <parameters name="ArduPlane">
      <param humanName="Log bitmask" name="ArduPlane:LOG_BITMASK" documentation="What to log" user="Advanced">
        <bitmask><bit code="0">Fast Attitude</bit><bit code="2">GPS</bit></bitmask>
        <field name="Bitmask">0:Fast Attitude,2:GPS</field>
      </param>
      <param humanName="Stall prevention" name="ArduPlane:STALL_PREVENTION" documentation="Enables it" user="Standard">
        <values><value code="0">Disabled</value><value code="1">Enabled</value></values>
      </param>
    </parameters>
    <parameters name="ArduCopter">
      <param humanName="Copter only" name="ArduCopter:ACRO_RP_RATE" documentation="x" user="Standard"></param>
    </parameters>
  </vehicles>
  <libraries>
    <parameters name="ARSPD_">
      <param humanName="Airspeed max" name="ARSPD_FBW_MAX" documentation="Max speed" user="Standard">
        <field name="Range">5 100</field><field name="Units">m/s</field><field name="Increment">1</field>
        <field name="RebootRequired">True</field>
      </param>
    </parameters>
  </libraries>
</paramfile>"#;

    #[test]
    fn parses_ardupilot_pdef_for_one_vehicle_plus_libraries() {
        let m = parse_pdef(PDEF, "ArduPlane").unwrap();
        assert_eq!(m.len(), 3, "plane params + library, not copter's");
        assert!(!m.contains_key("ACRO_RP_RATE"));
        assert_eq!(m["LOG_BITMASK"].bitmask, vec![(0, "Fast Attitude".into()), (2, "GPS".into())]);
        assert_eq!(m["LOG_BITMASK"].user, "Advanced");
        assert_eq!(m["STALL_PREVENTION"].values, vec![(0.0, "Disabled".into()), (1.0, "Enabled".into())]);
        let a = &m["ARSPD_FBW_MAX"];
        assert_eq!((a.range, a.units.as_str(), a.increment, a.reboot_required), (Some((5.0, 100.0)), "m/s", Some(1.0), true));
    }

    #[test]
    fn parses_mission_planner_metadata_section() {
        let xml = r#"<Params><ArduCopter2><RTL_ALT><DisplayName>RTL Altitude</DisplayName>
            <Range>200 300000</Range><Units>cm</Units><Values>0:Keep,1:Climb</Values>
            <ReadOnly>True</ReadOnly></RTL_ALT></ArduCopter2>
            <ArduPlane><X><DisplayName>plane</DisplayName></X></ArduPlane></Params>"#;
        let m = parse_mission_planner(xml, mp_sections(Firmware::ArduCopter)).unwrap();
        assert_eq!(m.len(), 1);
        let r = &m["RTL_ALT"];
        assert_eq!((r.display_name.as_str(), r.range, r.units.as_str(), r.read_only), ("RTL Altitude", Some((200.0, 300000.0)), "cm", true));
        assert_eq!(r.values, vec![(0.0, "Keep".into()), (1.0, "Climb".into())]);
    }

    #[test]
    fn civil_dates() {
        let dir = std::env::temp_dir().join("mcs-param-meta-test");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x");
        std::fs::write(&f, "x").unwrap();
        let d = modified_date(&f);
        assert_eq!(d.len(), 10);
        assert!(d.starts_with("20"), "{d}");
    }
}

#[cfg(test)]
mod real_files {
    use super::*;

    /// Parses real metadata files: MCS_PDEF=<apm.pdef.xml path>, plus Mission Planner's if installed.
    #[test]
    #[ignore]
    fn parse_real_metadata_files() {
        if let Ok(p) = std::env::var("MCS_PDEF") {
            let m = parse_pdef(&std::fs::read_to_string(p).unwrap(), "ArduPlane").unwrap();
            let lb = &m["LOG_BITMASK"];
            println!("pdef: {} params; LOG_BITMASK bits {}; SERVO1_FUNCTION values {}; ARSPD_FBW_MAX {:?} {}",
                m.len(), lb.bitmask.len(), m["SERVO1_FUNCTION"].values.len(), m["AIRSPEED_MAX"].range, m["AIRSPEED_MAX"].units);
        }
        for f in mission_planner_files() {
            if let Ok(t) = std::fs::read_to_string(&f) {
                let m = parse_mission_planner(&t, mp_sections(Firmware::ArduPlane)).unwrap();
                println!("{}: {} plane params; LOG_BITMASK bits {}", f.display(), m.len(), m.get("LOG_BITMASK").map(|x| x.bitmask.len()).unwrap_or(0));
            }
        }
    }
}
