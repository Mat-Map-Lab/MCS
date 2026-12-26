//! MAVLink Inspector: every message type seen on the link, per sending component, with its rate,
//! bandwidth and latest field values (the Debug column's "MAVLink Inspector" panel).
//!
//! The hub records each message the reader receives and each one MCS sends (as system
//! [`gcs_sysid`](crate::link::gcs_sysid)), keeping only the latest copy of each type and the
//! arrival times of the last few seconds, so recording is a lock, a small clone and a push. Field
//! values are turned into text only for the messages the UI has open, when it asks.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use mavlink::dialects::ardupilotmega::{MavComponent, MavMessage, MavType};
use mavlink::{MavHeader, MavlinkVersion, Message};
use num_traits::FromPrimitive;
use serde::{Deserialize, Serialize};

use crate::link::{GCS_COMPID, gcs_sysid};

/// Rates are averaged over this long; a message not seen for this long shows 0 Hz.
const RATE_WINDOW: Duration = Duration::from_secs(3);
/// Arrivals kept per message type (caps memory for a message sent very fast).
const MAX_ARRIVALS: usize = 1024;
/// MAVLink 2 frame bytes besides the payload: start, 9 header bytes, 2 checksum bytes.
const V2_OVERHEAD: usize = 12;

/// Which message: sender and message id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectorKey {
    pub sysid: u8,
    pub compid: u8,
    /// MAVLink message id.
    pub id: u32,
}

/// One field of a message, its value as text (enums by name, flags joined with `|`).
#[derive(Debug, Clone, Serialize)]
pub struct InspectorField {
    pub name: String,
    pub value: String,
}

/// One message type from one component.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectorMessage {
    pub key: InspectorKey,
    /// Message name, e.g. `ATTITUDE`.
    pub name: String,
    /// Messages per second over the last few seconds.
    pub rate_hz: f32,
    /// Bytes per second on the wire (MAVLink 2 framing), over the same time.
    pub bytes_per_sec: f32,
    /// How many have arrived (or been sent) since the link opened.
    pub count: u64,
    /// Milliseconds since the last one.
    pub age_ms: u64,
    /// The latest one's fields, alphabetical; only for the messages asked for.
    pub fields: Option<Vec<InspectorField>>,
}

/// A component that sent messages.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectorComponent {
    pub sysid: u8,
    pub compid: u8,
    /// MAV_COMPONENT name without its `MAV_COMP_ID_` prefix (`AUTOPILOT1`), if the id has one.
    pub component: Option<String>,
    /// MAV_TYPE from its heartbeat without `MAV_TYPE_` (`FIXED_WING`, `GCS`), once one arrived.
    pub mav_type: Option<String>,
    /// A ground station: MCS itself or another GCS on the link ("Show GCS traffic").
    pub gcs: bool,
    /// MCS itself: the messages are the ones MCS sent.
    pub ours: bool,
}

/// What the inspector panel shows.
#[derive(Debug, Clone, Default, Serialize)]
pub struct InspectorSnapshot {
    /// By system id, then component id.
    pub components: Vec<InspectorComponent>,
    /// By system id, component id, then name.
    pub messages: Vec<InspectorMessage>,
}

struct Entry {
    last: MavMessage,
    last_at: Instant,
    count: u64,
    /// Arrival time and wire size of the last [`RATE_WINDOW`].
    arrivals: VecDeque<(Instant, u16)>,
}

#[derive(Default)]
struct State {
    entries: BTreeMap<InspectorKey, Entry>,
    /// MAV_TYPE of each component's latest heartbeat.
    types: BTreeMap<(u8, u8), MavType>,
}

/// Recent messages per component and type. Cheap to record into from the link threads.
#[derive(Default)]
pub struct Inspector {
    state: Mutex<State>,
}

impl Inspector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Note a message received from (or sent as) `h`.
    pub fn record(&self, h: &MavHeader, m: &MavMessage) {
        self.record_at(h, m, Instant::now());
    }

    fn record_at(&self, h: &MavHeader, m: &MavMessage, now: Instant) {
        // Classic 8-bit system ids only, as the hub.
        let Ok(sysid) = u8::try_from(h.system_id) else { return };
        let size = wire_size(m) as u16;
        let key = InspectorKey {
            sysid,
            compid: h.component_id,
            id: m.message_id(),
        };
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let MavMessage::HEARTBEAT(hb) = m {
            state.types.insert((sysid, h.component_id), hb.mavtype);
        }
        match state.entries.get_mut(&key) {
            Some(e) => {
                e.last = m.clone();
                e.last_at = now;
                e.count += 1;
                if e.arrivals.len() >= MAX_ARRIVALS {
                    e.arrivals.pop_front();
                }
                e.arrivals.push_back((now, size));
                while e.arrivals.front().is_some_and(|(t, _)| now.duration_since(*t) > RATE_WINDOW) {
                    e.arrivals.pop_front();
                }
            }
            None => {
                state.entries.insert(
                    key,
                    Entry {
                        last: m.clone(),
                        last_at: now,
                        count: 1,
                        arrivals: VecDeque::from([(now, size)]),
                    },
                );
            }
        }
    }

    /// Forget everything (a new link).
    pub fn clear(&self) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = State::default();
    }

    /// Every message type seen; field values for those in `open`.
    pub fn snapshot(&self, open: &[InspectorKey]) -> InspectorSnapshot {
        self.snapshot_at(open, Instant::now())
    }

    fn snapshot_at(&self, open: &[InspectorKey], now: Instant) -> InspectorSnapshot {
        // Copy out under the lock; format the open messages after releasing it.
        let (mut messages, opened, components) = {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let mut messages = Vec::with_capacity(state.entries.len());
            let mut opened = Vec::new();
            let mut components: Vec<InspectorComponent> = Vec::new();
            for (key, e) in &state.entries {
                if components.last().is_none_or(|c| (c.sysid, c.compid) != (key.sysid, key.compid)) {
                    components.push(component(key.sysid, key.compid, state.types.get(&(key.sysid, key.compid))));
                }
                let (rate_hz, bytes_per_sec) = rates(&e.arrivals, now);
                if open.contains(key) {
                    opened.push((messages.len(), e.last.clone()));
                }
                messages.push(InspectorMessage {
                    key: *key,
                    name: e.last.message_name().to_string(),
                    rate_hz,
                    bytes_per_sec,
                    count: e.count,
                    age_ms: now.saturating_duration_since(e.last_at).as_millis() as u64,
                    fields: None,
                });
            }
            (messages, opened, components)
        };
        for (i, m) in opened {
            if let Some(row) = messages.get_mut(i) {
                row.fields = Some(fields(&m));
            }
        }
        messages.sort_by(|a, b| (a.key.sysid, a.key.compid, &a.name).cmp(&(b.key.sysid, b.key.compid, &b.name)));
        InspectorSnapshot { components, messages }
    }
}

/// A message's size on the wire, bytes: MAVLink 2 framing (trailing zeros of the payload left
/// out, as MAVLink 2 sends it), no signature.
pub(crate) fn wire_size(m: &MavMessage) -> usize {
    let mut payload = [0u8; 255];
    m.ser(MavlinkVersion::V2, &mut payload) + V2_OVERHEAD
}

fn component(sysid: u8, compid: u8, mav_type: Option<&MavType>) -> InspectorComponent {
    let ours = sysid == gcs_sysid() && compid == GCS_COMPID;
    let mav_type = if ours { Some(MavType::MAV_TYPE_GCS) } else { mav_type.copied() };
    InspectorComponent {
        sysid,
        compid,
        component: MavComponent::from_u8(compid).map(|c| format!("{c:?}").trim_start_matches("MAV_COMP_ID_").to_string()),
        mav_type: mav_type.map(|t| format!("{t:?}").trim_start_matches("MAV_TYPE_").to_string()),
        gcs: ours || mav_type == Some(MavType::MAV_TYPE_GCS),
        ours,
    }
}

/// Messages and bytes per second over the arrivals of the last [`RATE_WINDOW`].
fn rates(arrivals: &VecDeque<(Instant, u16)>, now: Instant) -> (f32, f32) {
    let recent: Vec<_> = arrivals.iter().filter(|(t, _)| now.saturating_duration_since(*t) <= RATE_WINDOW).collect();
    let (Some(first), Some(last)) = (recent.first(), recent.last()) else {
        return (0.0, 0.0);
    };
    // Between the first and the last arrival (n - 1 intervals), so a steady 1 Hz reads 1.0; a
    // single one in the window counts over the whole window.
    let span = last.0.duration_since(first.0).as_secs_f32();
    let (n, bytes, span) = if recent.len() >= 2 && span > 0.0 {
        (recent.len() - 1, recent.iter().skip(1).map(|(_, b)| *b as f32).sum::<f32>(), span)
    } else {
        (recent.len(), recent.iter().map(|(_, b)| *b as f32).sum::<f32>(), RATE_WINDOW.as_secs_f32())
    };
    (n as f32 / span, bytes / span)
}

/// A message's fields as text, alphabetical, from its serde form (the mavlink crate's `serde`
/// feature): enums are `{"type": NAME}`, flags `"A | B"`, char arrays strings.
fn fields(m: &MavMessage) -> Vec<InspectorField> {
    // Through a JSON string rather than `to_value`: the string writer prints an f32 in its
    // shortest form (0.04436675), `to_value` would widen it first (0.044366754591465).
    let value = serde_json::to_string(m).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    let Some(serde_json::Value::Object(map)) = value else { return Vec::new() };
    let mut fields: Vec<InspectorField> = map
        .into_iter()
        .filter(|(k, _)| k != "type")
        .map(|(name, v)| InspectorField { name, value: value_text(&v) })
        .collect();
    fields.sort_by(|a, b| a.name.cmp(&b.name));
    fields
}

fn value_text(v: &serde_json::Value) -> String {
    use serde_json::Value;
    match v {
        // serde_json writes a NaN or infinite float as null.
        Value::Null => "NaN".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(a) => format!("[{}]", a.iter().map(value_text).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => match o.get("type") {
            Some(Value::String(name)) if o.len() == 1 => name.clone(),
            _ => serde_json::to_string(o).unwrap_or_default(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mavlink::dialects::ardupilotmega as apm;

    fn header(sysid: u32, compid: u8) -> MavHeader {
        MavHeader {
            system_id: sysid,
            component_id: compid,
            sequence: 0,
        }
    }

    fn attitude(roll: f32) -> MavMessage {
        MavMessage::ATTITUDE(apm::ATTITUDE_DATA {
            time_boot_ms: 87894,
            roll,
            pitch: 0.04436675,
            ..Default::default()
        })
    }

    fn heartbeat(mavtype: MavType) -> MavMessage {
        MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA { mavtype, ..Default::default() })
    }

    #[test]
    fn rate_and_bandwidth_of_a_steady_stream() {
        let insp = Inspector::new();
        let t0 = Instant::now();
        // 4 Hz for 2 s.
        for i in 0..9 {
            insp.record_at(&header(1, 1), &attitude(0.1), t0 + Duration::from_millis(250 * i));
        }
        let snap = insp.snapshot_at(&[], t0 + Duration::from_millis(2000));
        let m = &snap.messages[0];
        assert_eq!(m.name, "ATTITUDE");
        assert_eq!(m.count, 9);
        assert!((m.rate_hz - 4.0).abs() < 0.01, "{}", m.rate_hz);
        // MAVLink 2 drops trailing zero bytes: ATTITUDE's payload ends after pitch (12 bytes),
        // + 12 bytes of framing = 24 bytes, 4 a second.
        assert!((m.bytes_per_sec - 96.0).abs() < 0.1, "{}", m.bytes_per_sec);
        assert!(m.fields.is_none(), "fields only when asked for");
    }

    #[test]
    fn a_stream_that_stopped_reads_zero() {
        let insp = Inspector::new();
        let t0 = Instant::now();
        insp.record_at(&header(1, 1), &attitude(0.1), t0);
        insp.record_at(&header(1, 1), &attitude(0.1), t0 + Duration::from_millis(100));
        let m = &insp.snapshot_at(&[], t0 + Duration::from_secs(10)).messages[0];
        assert_eq!(m.rate_hz, 0.0);
        assert_eq!(m.age_ms, 9900);
        assert_eq!(m.count, 2);
    }

    #[test]
    fn fields_of_open_messages_as_text() {
        let insp = Inspector::new();
        let t0 = Instant::now();
        insp.record_at(&header(1, 1), &attitude(f32::NAN), t0);
        insp.record_at(&header(1, 1), &heartbeat(MavType::MAV_TYPE_FIXED_WING), t0);
        let att = InspectorKey { sysid: 1, compid: 1, id: 30 };
        let snap = insp.snapshot_at(&[att], t0);
        let open: Vec<_> = snap.messages.iter().filter(|m| m.fields.is_some()).collect();
        assert_eq!(open.len(), 1);
        let fields = open[0].fields.as_ref().unwrap();
        let get = |n: &str| fields.iter().find(|f| f.name == n).map(|f| f.value.as_str());
        // Alphabetical, f32 in its shortest form, NaN readable.
        assert_eq!(fields.first().map(|f| f.name.as_str()), Some("pitch"));
        assert_eq!(get("pitch"), Some("0.04436675"));
        assert_eq!(get("roll"), Some("NaN"));
        assert_eq!(get("time_boot_ms"), Some("87894"));
        assert_eq!(get("type"), None);

        let hb = InspectorKey { sysid: 1, compid: 1, id: 0 };
        let snap = insp.snapshot_at(&[hb], t0);
        let fields = snap.messages.iter().find(|m| m.key == hb).unwrap().fields.clone().unwrap();
        let get = |n: &str| fields.iter().find(|f| f.name == n).map(|f| f.value.clone());
        assert_eq!(get("mavtype").as_deref(), Some("MAV_TYPE_FIXED_WING"));
    }

    #[test]
    fn text_and_arrays() {
        let st = MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
            text: "PreArm: hello".into(),
            ..Default::default()
        });
        let f = fields(&st);
        assert_eq!(f.iter().find(|f| f.name == "text").map(|f| f.value.as_str()), Some("PreArm: hello"));
        assert_eq!(
            f.iter().find(|f| f.name == "severity").map(|f| f.value.as_str()),
            Some("MAV_SEVERITY_EMERGENCY")
        );
        let q = MavMessage::ATTITUDE_QUATERNION(apm::ATTITUDE_QUATERNION_DATA {
            repr_offset_q: [1.0, 0.5, 0.0, 0.0],
            ..Default::default()
        });
        assert_eq!(
            fields(&q).iter().find(|f| f.name == "repr_offset_q").map(|f| f.value.as_str()),
            Some("[1.0, 0.5, 0.0, 0.0]")
        );
    }

    #[test]
    fn components_sorted_with_types_and_gcs() {
        let insp = Inspector::new();
        let t0 = Instant::now();
        insp.record_at(&header(255, 190), &heartbeat(MavType::MAV_TYPE_GCS), t0);
        insp.record_at(&header(1, 1), &heartbeat(MavType::MAV_TYPE_QUADROTOR), t0);
        insp.record_at(&header(1, 1), &attitude(0.0), t0);
        insp.record_at(&header(1, 154), &heartbeat(MavType::MAV_TYPE_GIMBAL), t0);
        insp.record_at(&header(2, 1), &heartbeat(MavType::MAV_TYPE_GCS), t0);
        // Extended system ids are not shown (as the hub).
        insp.record_at(&header(300, 1), &attitude(0.0), t0);
        let snap = insp.snapshot_at(&[], t0);
        let ids: Vec<_> = snap.components.iter().map(|c| (c.sysid, c.compid)).collect();
        assert_eq!(ids, [(1, 1), (1, 154), (2, 1), (255, 190)]);
        let c = &snap.components[0];
        assert_eq!(
            (c.component.as_deref(), c.mav_type.as_deref(), c.gcs, c.ours),
            (Some("AUTOPILOT1"), Some("QUADROTOR"), false, false)
        );
        assert_eq!(snap.components[1].component.as_deref(), Some("GIMBAL"));
        assert!(snap.components[2].gcs && !snap.components[2].ours);
        assert!(snap.components[3].gcs && snap.components[3].ours);
        let names: Vec<_> = snap
            .messages
            .iter()
            .filter(|m| m.key.sysid == 1 && m.key.compid == 1)
            .map(|m| m.name.as_str())
            .collect();
        assert_eq!(names, ["ATTITUDE", "HEARTBEAT"]);

        insp.clear();
        assert!(insp.snapshot_at(&[], t0).messages.is_empty());
    }
}
