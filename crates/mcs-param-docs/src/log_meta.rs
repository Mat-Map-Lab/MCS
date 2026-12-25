//! Onboard log (DataFlash) documentation: what each logged message and field is, from ArduPilot's
//! LogMessages.xml (autotest.ardupilot.org/LogMessages/<Plane>/LogMessages.xml), the vehicle's
//! latest. Downloaded once a week at most into the parameter docs' cache folder; offline, the copy
//! there (however old); none: no docs (names only).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::param_meta::{get_text, write_atomic};
use mcs_vehicle::modes::Firmware;

/// One logged message's documentation.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LogMessageDoc {
    pub description: String,
    /// Field name → what it is.
    pub fields: HashMap<String, String>,
}

/// A vehicle's onboard log documentation.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LogDocs {
    /// Message name (ATT, GPS…) → its documentation.
    pub messages: HashMap<String, LogMessageDoc>,
}

const SERVER: &str = "https://autotest.ardupilot.org/LogMessages";
/// Downloaded again after this long (it follows ArduPilot's development).
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// The largest file accepted (they are about 0.5 MB).
const MAX_BYTES: u64 = 16 << 20;

/// The vehicle's folder on the server.
fn family(fw: Firmware) -> Option<&'static str> {
    match fw {
        Firmware::ArduPlane => Some("Plane"),
        Firmware::ArduCopter => Some("Copter"),
        Firmware::ArduRover => Some("Rover"),
        Firmware::ArduSub => Some("Sub"),
        _ => None,
    }
}

fn cache_file(cache_dir: &Path, family: &str) -> PathBuf {
    cache_dir.join(format!("{family}.LogMessages.xml"))
}

/// The vehicle's log documentation: the cached copy while fresh, else downloaded (when `online`,
/// at most once an hour per vehicle type after a failure), else the cached copy however old. A
/// cached copy that doesn't read as LogMessages.xml counts as none. Err when there is none.
pub fn load(fw: Firmware, cache_dir: &Path, online: bool) -> Result<LogDocs, String> {
    let family = family(fw).ok_or("No log documentation for this vehicle type")?;
    let file = cache_file(cache_dir, family);
    let age = std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    let kept = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| parse(&t).ok())
        .filter(|d| !d.messages.is_empty());
    if let Some(docs) = &kept
        && age.is_some_and(|a| a <= MAX_AGE)
    {
        return Ok(docs.clone());
    }
    if online && may_try(family) {
        match get_text(&format!("{SERVER}/{family}/LogMessages.xml"), MAX_BYTES) {
            // Kept only if it parses (a captive portal's page must not replace a good copy).
            Ok(text) => match parse(&text) {
                Ok(docs) if !docs.messages.is_empty() => {
                    let _ = write_atomic(&file, text.as_bytes());
                    return Ok(docs);
                }
                _ => log::warn!("log docs: the {family} file downloaded isn't LogMessages.xml"),
            },
            Err(e) => log::info!("log docs: {family} not downloaded ({e}); using the copy kept, if any"),
        }
        tried(family);
    }
    kept.ok_or_else(|| format!("No {family} log documentation (offline?)"))
}

/// After a failed download, how long until the next try (each log opened would try again).
const RETRY: Duration = Duration::from_secs(3600);
static FAILED: Mutex<Vec<(&'static str, Instant)>> = Mutex::new(Vec::new());

fn may_try(family: &str) -> bool {
    let failed = FAILED.lock().unwrap_or_else(|e| e.into_inner());
    !failed.iter().any(|(f, at)| *f == family && at.elapsed() < RETRY)
}

fn tried(family: &'static str) {
    let mut failed = FAILED.lock().unwrap_or_else(|e| e.into_inner());
    failed.retain(|(f, _)| *f != family);
    failed.push((family, Instant::now()));
}

/// ArduPilot's LogMessages.xml: <loggermessages><logformat name="ATT"><description>…
/// <fields><field name="Roll"><description>…
pub fn parse(text: &str) -> Result<LogDocs, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| e.to_string())?;
    let child_text = |n: roxmltree::Node, tag: &str| {
        n.children()
            .find(|c| c.has_tag_name(tag))
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string())
            .unwrap_or_default()
    };
    let mut out = LogDocs::default();
    for f in doc.descendants().filter(|n| n.has_tag_name("logformat")) {
        let Some(name) = f.attribute("name") else { continue };
        let fields = f
            .children()
            .filter(|c| c.has_tag_name("fields"))
            .flat_map(|c| c.children().filter(|x| x.has_tag_name("field")))
            .filter_map(|x| Some((x.attribute("name")?.to_string(), child_text(x, "description"))))
            .collect();
        out.messages.insert(
            name.to_string(),
            LogMessageDoc {
                description: child_text(f, "description"),
                fields,
            },
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<loggermessages>
  <logformat name="AETR">
    <description>Normalised pre-mixer control surface outputs</description>
    <fields>
      <field name="TimeUS" units="μs" type="uint64_t"><description>Time since system startup</description></field>
      <field name="Elev" units="" type="float">
        <description>Pre-mixer value for elevator output (between -4500 and 4500)</description>
      </field>
    </fields>
  </logformat>
  <logformat name="EMPTY"></logformat>
</loggermessages>"#;

    #[test]
    fn parses_messages_and_fields() {
        let d = parse(SAMPLE).unwrap();
        let d = d.messages;
        assert_eq!(d["AETR"].description, "Normalised pre-mixer control surface outputs");
        assert_eq!(d["AETR"].fields["Elev"], "Pre-mixer value for elevator output (between -4500 and 4500)");
        assert!(d["EMPTY"].fields.is_empty());
        assert!(parse("<html>captive portal").is_err());
    }

    #[test]
    fn offline_uses_the_copy_kept() {
        let dir = std::env::temp_dir().join(format!("mcs-log-meta-{}", std::process::id()));
        assert!(load(Firmware::ArduPlane, &dir, false).is_err(), "none kept");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(cache_file(&dir, "Plane"), SAMPLE).unwrap();
        let d = load(Firmware::ArduPlane, &dir, false);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(d.unwrap().messages.contains_key("AETR"));
        assert!(load(Firmware::Px4, &dir, false).is_err());
    }
}
