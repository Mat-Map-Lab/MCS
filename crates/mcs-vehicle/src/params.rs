//! Vehicle parameters (https://mavlink.io/en/services/parameter.html).
//!
//! Download: ArduPilot first via MAVLink FTP (`@PARAM/param.pck?withdefaults=1`: the whole list in
//! a few dozen packets, including each parameter's default value); otherwise, or for PX4, the
//! classic PARAM_REQUEST_LIST stream, re-requesting any indices that were lost.
//! Set: PARAM_SET, confirmed by the PARAM_VALUE the autopilot echoes back (retried).
//!
//! Value encoding: ArduPilot sends every value as a float holding the number ("C cast"); PX4
//! puts integer parameters' raw bits in the float ("bytewise"). Both are handled here, so the
//! rest of MCS only sees plain numbers.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::{self as apm, MavCmd, MavMessage, MavParamType};
use num_traits::FromPrimitive;
use serde::{Deserialize, Serialize};

use crate::hub::Hub;
use crate::mission::Progress;
use crate::modes::Firmware;
use crate::wait::finish;

/// One parameter as the UI sees it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Param {
    pub name: String,
    pub value: f64,
    /// MAV_PARAM_TYPE number (9 = float, 6 = int32…); needed to write it back.
    pub ptype: u8,
    /// Firmware default, when the autopilot reported it (ArduPilot via MAVFTP).
    pub default: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamSet {
    pub params: Vec<Param>,
    /// True when `default` is filled in (MAVFTP download with defaults).
    pub has_defaults: bool,
    /// How the list was fetched (shown in the UI).
    pub via: ParamSource,
}

/// How a parameter list was fetched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamSource {
    /// MAVFTP `param.pck` (with defaults).
    Ftp,
    /// PARAM_REQUEST_LIST.
    List,
    /// A telemetry log being played back: what the log shows the vehicle had (`crate::playback`).
    Log,
}

const LIST_IDLE: Duration = Duration::from_millis(1500);
const SET_TIMEOUT: Duration = Duration::from_millis(1500);
const RETRIES: usize = 3;
/// How often a wait for an answer looks whether its link is still open.
const LINK_CHECK: Duration = Duration::from_millis(100);
const LINK_CHANGED: &str = "the link changed";

// ---------------------------------------------------------------------------------------------
// Value encoding
// ---------------------------------------------------------------------------------------------

fn bytewise(fw: Firmware) -> bool {
    fw == Firmware::Px4
}

fn is_int(t: MavParamType) -> bool {
    !matches!(t, MavParamType::MAV_PARAM_TYPE_REAL32 | MavParamType::MAV_PARAM_TYPE_REAL64)
}

/// The number a PARAM_VALUE float stands for.
pub fn decode_value(fw: Firmware, raw: f32, t: MavParamType) -> f64 {
    if !(bytewise(fw) && is_int(t)) {
        return raw as f64;
    }
    let bits = raw.to_bits();
    match t {
        MavParamType::MAV_PARAM_TYPE_UINT8 => (bits & 0xff) as f64,
        MavParamType::MAV_PARAM_TYPE_INT8 => (bits as u8 as i8) as f64,
        MavParamType::MAV_PARAM_TYPE_UINT16 => (bits & 0xffff) as f64,
        MavParamType::MAV_PARAM_TYPE_INT16 => (bits as u16 as i16) as f64,
        MavParamType::MAV_PARAM_TYPE_UINT32 => bits as f64,
        _ => bits as i32 as f64,
    }
}

/// The PARAM_SET float for a number.
pub fn encode_value(fw: Firmware, value: f64, t: MavParamType) -> f32 {
    if !(bytewise(fw) && is_int(t)) {
        return value as f32;
    }
    let v = value.round();
    let bits: u32 = match t {
        MavParamType::MAV_PARAM_TYPE_UINT8 => v as u8 as u32,
        MavParamType::MAV_PARAM_TYPE_INT8 => v as i8 as u8 as u32,
        MavParamType::MAV_PARAM_TYPE_UINT16 => v as u16 as u32,
        MavParamType::MAV_PARAM_TYPE_INT16 => v as i16 as u16 as u32,
        MavParamType::MAV_PARAM_TYPE_UINT32 => v as u32,
        _ => v as i32 as u32,
    };
    f32::from_bits(bits)
}

fn param_type(n: u8) -> MavParamType {
    MavParamType::from_u8(n).unwrap_or(MavParamType::MAV_PARAM_TYPE_REAL32)
}

pub(crate) fn id_str(id: &mavlink::types::CharArray<16>) -> String {
    id.to_str().unwrap_or("").trim_end_matches('\0').to_string()
}

// ---------------------------------------------------------------------------------------------
// ArduPilot packed parameter file (param.pck), per ArduPilot's AP_Filesystem documentation:
//   header: u16 magic (0x671b, or 0x671c with defaults), u16 num_params, u16 total_params
//   per param: u8 type:4 | flags:4, u8 common_len:4 | (name_len - 1):4, name bytes, value
//   (and a default value after it when flags bit 0 is set); zero bytes between entries are padding.
// ---------------------------------------------------------------------------------------------

const PCK_MAGIC: u16 = 0x671b;
pub(crate) const PCK_MAGIC_DEFAULTS: u16 = 0x671c;

pub fn unpack_pck(data: &[u8]) -> Result<ParamSet, String> {
    let bad = || "malformed param.pck".to_string();
    let Some(&[m0, m1, n0, n1, _, _]) = data.first_chunk() else {
        return Err(bad());
    };
    let magic = u16::from_le_bytes([m0, m1]);
    let num_params = u16::from_le_bytes([n0, n1]) as usize;
    let with_defaults = match magic {
        PCK_MAGIC => false,
        PCK_MAGIC_DEFAULTS => true,
        _ => return Err(format!("param.pck: unknown format {magic:#x}")),
    };
    let mut p = 6;
    let mut last = String::new();
    let mut params = Vec::with_capacity(num_params);
    loop {
        while data.get(p) == Some(&0) {
            p += 1; // padding
        }
        let Some(&type_flags) = data.get(p) else { break };
        let lens = *data.get(p + 1).ok_or_else(bad)?;
        p += 2;
        let ptype = type_flags & 0x0f;
        let flags = type_flags >> 4;
        let common = (lens & 0x0f) as usize;
        let name_len = ((lens >> 4) & 0x0f) as usize + 1;
        let (Some(shared), Some(rest)) = (last.get(..common), data.get(p..p + name_len)) else {
            return Err(bad());
        };
        let mut name = shared.to_string();
        name.push_str(&String::from_utf8_lossy(rest));
        p += name_len;
        let (size, mav) = match ptype {
            1 => (1, MavParamType::MAV_PARAM_TYPE_INT8),
            2 => (2, MavParamType::MAV_PARAM_TYPE_INT16),
            3 => (4, MavParamType::MAV_PARAM_TYPE_INT32),
            4 => (4, MavParamType::MAV_PARAM_TYPE_REAL32),
            _ => return Err(format!("param.pck: unknown type {ptype} for {name}")),
        };
        let read = |at: usize| -> Option<f64> {
            let b = data.get(at..at + size)?;
            Some(match ptype {
                1 => *b.first()? as i8 as f64,
                2 => i16::from_le_bytes(*b.first_chunk()?) as f64,
                3 => i32::from_le_bytes(*b.first_chunk()?) as f64,
                _ => f32::from_le_bytes(*b.first_chunk()?) as f64,
            })
        };
        let value = read(p).ok_or_else(bad)?;
        p += size;
        let default = if !with_defaults {
            None
        } else if flags & 1 != 0 {
            let d = read(p).ok_or_else(bad)?;
            p += size;
            Some(d)
        } else {
            Some(value) // no separate default: the value is the default
        };
        last = name.clone();
        params.push(Param {
            name,
            value,
            ptype: mav as u8,
            default,
        });
    }
    if params.len() != num_params {
        return Err(format!("param.pck: expected {num_params} parameters, found {}", params.len()));
    }
    Ok(ParamSet {
        params,
        has_defaults: with_defaults,
        via: ParamSource::Ftp,
    })
}

// ---------------------------------------------------------------------------------------------
// Download
// ---------------------------------------------------------------------------------------------

/// Read every parameter from a component of system `sysid` (None: its autopilot; another
/// component, e.g. an ADS-B receiver or an mLRS radio, gets the list protocol only).
/// `progress(done, total)`. While a telemetry log plays: the values the log shows the component
/// had at the moment shown (none when the log has none). It fails once the link it began on closes.
pub fn download(hub: &Hub, sysid: u8, compid: Option<u8>, progress: Progress) -> Result<ParamSet, String> {
    finish(download_async(hub, sysid, compid, progress))
}

/// [`download`], awaited (`crate::wait`).
pub async fn download_async(hub: &Hub, sysid: u8, compid: Option<u8>, progress: Progress<'_>) -> Result<ParamSet, String> {
    let link = hub.link_id();
    let autopilot = hub.is_autopilot(sysid, compid);
    let (compid, fw) = hub.component_target(sysid, compid)?;
    if let Some(player) = hub.playback() {
        return Ok(player.params(sysid, compid));
    }
    // Not from a browser's page: MCS on the PC talks to the vehicle's one FTP session, and answers a
    // list it has read itself.
    if autopilot && fw != Firmware::Px4 && !crate::page_link::is_page() {
        let started = Instant::now();
        let ftp = crate::ftp::read_file(hub, sysid, compid, "@PARAM/param.pck?withdefaults=1", &|done, total| {
            // Bytes, not parameters; good enough for a progress bar.
            if total > 0 {
                progress(done, total);
            }
        });
        if hub.link_id() != link {
            return Err(LINK_CHANGED.into());
        }
        match ftp.and_then(|bytes| unpack_pck(&bytes)) {
            Ok(set) if !set.params.is_empty() => {
                // No PARAM_VALUE went by: tell the GCS relay what was read, as those would have.
                hub.remember_params(link, started, sysid, compid, as_param_values(fw, &set.params));
                return Ok(set);
            }
            Ok(_) => log::info!("param.pck empty; using the parameter list protocol"),
            Err(e) => log::info!("parameters over FTP unavailable ({e}); using the parameter list protocol"),
        }
    }
    download_list(hub, link, sysid, compid, fw, progress).await
}

/// A list read over MAVFTP as the PARAM_VALUEs the list protocol would have sent (numbered in
/// the list's order, values encoded for the firmware).
fn as_param_values(fw: Firmware, params: &[Param]) -> Vec<apm::PARAM_VALUE_DATA> {
    let count = params.len().min(u16::MAX as usize - 1) as u16;
    params
        .iter()
        .take(count as usize)
        .enumerate()
        .map(|(i, p)| {
            let t = MavParamType::from_u8(p.ptype).unwrap_or(MavParamType::MAV_PARAM_TYPE_REAL32);
            apm::PARAM_VALUE_DATA {
                param_value: encode_value(fw, p.value, t),
                param_count: count,
                param_index: i as u16,
                param_id: p.name.as_str().into(),
                param_type: t,
            }
        })
        .collect()
}

/// Download with the classic parameter protocol only (no FTP, so no defaults).
pub fn download_without_ftp(hub: &Hub, sysid: u8, compid: Option<u8>, progress: Progress) -> Result<ParamSet, String> {
    let link = hub.link_id();
    let (compid, fw) = hub.component_target(sysid, compid)?;
    finish(download_list(hub, link, sysid, compid, fw, progress))
}

/// On link `link` only: the next one may bring another vehicle, with the same ids even.
async fn download_list(hub: &Hub, link: u64, sysid: u8, compid: u8, fw: Firmware, progress: Progress<'_>) -> Result<ParamSet, String> {
    let sub =
        hub.subscribe(move |h: &MavHeader, m: &MavMessage| h.system_id == sysid as u32 && h.component_id == compid && matches!(m, MavMessage::PARAM_VALUE(_)));
    // The next PARAM_VALUE, or None after `wait`.
    let next = async |wait: Duration| {
        let until = Instant::now() + wait;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let m = sub.next(left.min(LINK_CHECK)).await;
            if hub.link_id() != link {
                return Err(LINK_CHANGED.to_string());
            }
            match m {
                Some((_, MavMessage::PARAM_VALUE(p))) => return Ok(Some(p)),
                _ if Instant::now() >= until => return Ok(None),
                _ => {}
            }
        }
    };
    let mut got: BTreeMap<u16, Param> = BTreeMap::new();
    let mut total: Option<usize> = None;

    let list = MavMessage::PARAM_REQUEST_LIST(apm::PARAM_REQUEST_LIST_DATA {
        target_system: sysid,
        target_component: compid,
    });
    let take = |p: &apm::PARAM_VALUE_DATA, got: &mut BTreeMap<u16, Param>, total: &mut Option<usize>| {
        if p.param_index == u16::MAX {
            return; // unsolicited change, not part of the list
        }
        *total = Some(p.param_count as usize);
        got.insert(
            p.param_index,
            Param {
                name: id_str(&p.param_id),
                value: decode_value(fw, p.param_value, p.param_type),
                ptype: p.param_type as u8,
                default: None,
            },
        );
    };

    // The initial stream.
    for attempt in 0..RETRIES {
        if attempt > 0 && !got.is_empty() {
            break;
        }
        hub.send_on(link, &list)?;
        let mut idle = Instant::now() + LIST_IDLE;
        while let Some(left) = idle.checked_duration_since(Instant::now()) {
            let Some(p) = next(left).await? else { break };
            take(&p, &mut got, &mut total);
            idle = Instant::now() + LIST_IDLE;
            if let Some(t) = total {
                progress(got.len(), t);
                if got.len() >= t {
                    break;
                }
            }
        }
    }
    let Some(total) = total else {
        return Err("no parameters received from the vehicle".into());
    };

    // Fill gaps one index at a time (a few rounds; radios drop packets).
    for _ in 0..10 {
        let missing: Vec<u16> = (0..total as u16).filter(|i| !got.contains_key(i)).collect();
        if missing.is_empty() {
            break;
        }
        for chunk in missing.chunks(10) {
            for &i in chunk {
                hub.send_on(
                    link,
                    &MavMessage::PARAM_REQUEST_READ(apm::PARAM_REQUEST_READ_DATA {
                        param_index: i as i16,
                        target_system: sysid,
                        target_component: compid,
                        param_id: "".into(),
                    }),
                )?;
            }
            let deadline = Instant::now() + SET_TIMEOUT;
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                let Some(p) = next(left).await? else { break };
                take(&p, &mut got, &mut Some(total));
                progress(got.len(), total);
                if chunk.iter().all(|i| got.contains_key(i)) {
                    break;
                }
            }
        }
    }
    if got.len() < total {
        return Err(format!("received {} of {total} parameters; try Refresh", got.len()));
    }
    Ok(ParamSet {
        params: got.into_values().collect(),
        has_defaults: false,
        via: ParamSource::List,
    })
}

// ---------------------------------------------------------------------------------------------
// Set / commit
// ---------------------------------------------------------------------------------------------

/// Read one parameter by name: its value and MAV_PARAM_TYPE (what [`set`] needs). Errors when
/// the vehicle doesn't answer, which is what it does for a name it doesn't have.
pub fn read_one(hub: &Hub, sysid: u8, name: &str) -> Result<(f64, u8), String> {
    finish(read_one_async(hub, sysid, name))
}

/// [`read_one`], awaited (`crate::wait`).
pub async fn read_one_async(hub: &Hub, sysid: u8, name: &str) -> Result<(f64, u8), String> {
    let (compid, fw) = hub.vehicle_target(sysid)?;
    if !valid_name(name) {
        return Err(format!("invalid parameter name {name:?}"));
    }
    let epoch = hub.sources_epoch();
    if let Some(player) = hub.playback() {
        let set = player.params(sysid, compid);
        let p = set.params.into_iter().find(|p| p.name == name);
        if let Some(p) = &p {
            hub.remember_param(epoch, sysid, name, p.value);
        }
        return p.map(|p| (p.value, p.ptype)).ok_or_else(|| format!("{name} isn't in the telemetry log"));
    }
    let wanted = name.to_string();
    let sub = hub.subscribe(move |h: &MavHeader, m: &MavMessage| {
        h.system_id == sysid as u32 && h.component_id == compid && matches!(m, MavMessage::PARAM_VALUE(p) if id_str(&p.param_id) == wanted)
    });
    let msg = MavMessage::PARAM_REQUEST_READ(apm::PARAM_REQUEST_READ_DATA {
        param_index: -1,
        target_system: sysid,
        target_component: compid,
        param_id: name.into(),
    });
    for _ in 0..RETRIES {
        hub.send(&msg)?;
        if let Some((_, MavMessage::PARAM_VALUE(p))) = sub.next(SET_TIMEOUT).await {
            return Ok((decode_value(fw, p.param_value, p.param_type), p.param_type as u8));
        }
    }
    Err(format!("the vehicle has no parameter {name} (no answer when asked for it)"))
}

/// Set one parameter of a component of system `sysid` (None: its autopilot); returns the value
/// it now reports (it may refuse or clamp). `link`: the link the vehicle was picked on
/// ([`Hub::link_id`]); once another is open, nothing more is sent and no answer counts (the same
/// ids may be another vehicle).
pub fn set(hub: &Hub, link: u64, sysid: u8, compid: Option<u8>, name: &str, value: f64, ptype: u8) -> Result<f64, String> {
    finish(set_async(hub, link, sysid, compid, name, value, ptype))
}

/// [`set`], awaited (`crate::wait`).
pub async fn set_async(hub: &Hub, link: u64, sysid: u8, compid: Option<u8>, name: &str, value: f64, ptype: u8) -> Result<f64, String> {
    let (compid, fw) = hub.component_target(sysid, compid)?;
    if name.is_empty() || name.len() > 16 {
        return Err(format!("invalid parameter name {name:?}"));
    }
    let t = param_type(ptype);
    let wanted = name.to_string();
    let sub = hub.subscribe(move |h: &MavHeader, m: &MavMessage| {
        h.system_id == sysid as u32 && h.component_id == compid && matches!(m, MavMessage::PARAM_VALUE(p) if id_str(&p.param_id) == wanted)
    });
    let msg = MavMessage::PARAM_SET(apm::PARAM_SET_DATA {
        param_value: encode_value(fw, value, t),
        target_system: sysid,
        target_component: compid,
        param_id: name.into(),
        param_type: t,
    });
    for _ in 0..RETRIES {
        hub.send_on(link, &msg)?;
        if let Some((_, MavMessage::PARAM_VALUE(p))) = sub.next(SET_TIMEOUT).await {
            if hub.link_id() != link {
                return Err("the link changed".into());
            }
            return Ok(decode_value(fw, p.param_value, p.param_type));
        }
    }
    Err(format!("no reply from vehicle setting {name}"))
}

/// Send a parameter set to the autopilot of `sysid` without waiting for its echo: for a change
/// that cuts the link before the echo comes (CAN_SLCAN_SERNUM switches the port to SLCAN).
pub fn set_blind(hub: &Hub, sysid: u8, name: &str, value: f64, ptype: u8) -> Result<(), String> {
    let (compid, fw) = hub.vehicle_target(sysid)?;
    let t = param_type(ptype);
    let msg = MavMessage::PARAM_SET(apm::PARAM_SET_DATA {
        param_value: encode_value(fw, value, t),
        target_system: sysid,
        target_component: compid,
        param_id: name.into(),
        param_type: t,
    });
    hub.send(&msg)
}

/// Save parameters to a component's permanent storage (MAV_CMD_PREFLIGHT_STORAGE; None: the
/// autopilot). ArduPilot already stores every set immediately; this is for those that don't.
pub fn commit(hub: &Hub, sysid: u8, compid: Option<u8>) -> Result<(), String> {
    hub.command_long_to(sysid, compid, MavCmd::MAV_CMD_PREFLIGHT_STORAGE, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
}

// ---------------------------------------------------------------------------------------------
// .param files
// ---------------------------------------------------------------------------------------------

fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 16 && n.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// Parse a parameter file: Mission Planner / ArduPilot (`NAME,VALUE` or `NAME VALUE`, `#`
/// comments) or QGroundControl (`sysid compid NAME VALUE type`, tab separated).
pub fn parse_param_file(text: &str) -> Result<Vec<(String, f64)>, String> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split([',', ' ', '\t']).filter(|s| !s.is_empty()).collect();
        let (name, value) = match *cols.as_slice() {
            // QGroundControl's
            [sysid, compid, name, value, _, ..] if sysid.parse::<u8>().is_ok() && compid.parse::<u8>().is_ok() => (name, value),
            [name, value, ..] => (name, value),
            _ => return Err(format!("line {}: expected NAME,VALUE", i + 1)),
        };
        if !valid_name(name) {
            return Err(format!("line {}: invalid parameter name {name:?}", i + 1));
        }
        let v: f64 = value.parse().map_err(|_| format!("line {}: invalid number {value:?} for {name}", i + 1))?;
        out.push((name.to_string(), v));
    }
    Ok(out)
}

/// Write a Mission Planner / ArduPilot style `.param` file (`NAME,VALUE`, sorted by name).
pub fn write_param_file(params: &[(String, f64)]) -> String {
    let mut sorted: Vec<&(String, f64)> = params.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut s = String::new();
    for (name, value) in sorted {
        // Shortest text that reads back to the same single-precision value.
        s.push_str(&format!("{name},{}\n", *value as f32));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a param.pck by hand: header, then entries (type, flags, name, value, default).
    fn pck(with_defaults: bool, entries: &[(&str, u8, &[u8], Option<&[u8]>)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(if with_defaults { PCK_MAGIC_DEFAULTS } else { PCK_MAGIC }).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        let mut last = "";
        for (i, (name, ptype, value, default)) in entries.iter().enumerate() {
            if i == 1 {
                out.extend_from_slice(&[0, 0]); // padding between entries
            }
            let common = name.bytes().zip(last.bytes()).take_while(|(a, b)| a == b).count().min(15);
            let rest = &name[common..];
            out.push(ptype | if default.is_some() { 0x10 } else { 0 });
            out.push(common as u8 | (((rest.len() - 1) as u8) << 4));
            out.extend_from_slice(rest.as_bytes());
            out.extend_from_slice(value);
            if let Some(d) = default {
                out.extend_from_slice(d);
            }
            last = name;
        }
        out
    }

    #[test]
    fn unpacks_param_pck_with_shared_prefixes_and_defaults() {
        let data = pck(
            true,
            &[
                ("ARSPD_TYPE", 1, &[2], Some(&[1])),
                ("ARSPD_USE", 1, &[1], None),
                ("ARSPD_FBW_MAX", 4, &25.5f32.to_le_bytes(), Some(&22.0f32.to_le_bytes())),
                ("LOG_BITMASK", 3, &65535i32.to_le_bytes(), None),
            ],
        );
        let set = unpack_pck(&data).unwrap();
        assert!(set.has_defaults);
        let got: Vec<(&str, f64, Option<f64>, u8)> = set.params.iter().map(|p| (p.name.as_str(), p.value, p.default, p.ptype)).collect();
        assert_eq!(
            got,
            vec![
                ("ARSPD_TYPE", 2.0, Some(1.0), MavParamType::MAV_PARAM_TYPE_INT8 as u8),
                ("ARSPD_USE", 1.0, Some(1.0), MavParamType::MAV_PARAM_TYPE_INT8 as u8),
                ("ARSPD_FBW_MAX", 25.5, Some(22.0), MavParamType::MAV_PARAM_TYPE_REAL32 as u8),
                ("LOG_BITMASK", 65535.0, Some(65535.0), MavParamType::MAV_PARAM_TYPE_INT32 as u8),
            ]
        );
    }

    #[test]
    fn a_pck_with_damaged_names_is_refused() {
        // A name byte that is no text becomes a character of 3 bytes; the next name shares 1 of them.
        let mut d = Vec::new();
        for n in [PCK_MAGIC, 2, 2] {
            d.extend_from_slice(&n.to_le_bytes());
        }
        d.extend_from_slice(&[1, 0x00, 0xff, 7]);
        d.extend_from_slice(&[1, 0x01, b'A', 7]);
        assert!(unpack_pck(&d).is_err());
    }

    #[test]
    fn rejects_truncated_or_unknown_pck() {
        let data = pck(false, &[("A_B", 3, &7i32.to_le_bytes(), None)]);
        assert_eq!(unpack_pck(&data).unwrap().params[0].default, None);
        assert!(unpack_pck(&data[..data.len() - 2]).is_err());
        assert!(unpack_pck(&[1, 2, 0, 0, 0, 0]).is_err());
    }

    #[test]
    fn px4_integers_are_bytewise_ardupilot_are_numeric() {
        let t = MavParamType::MAV_PARAM_TYPE_INT32;
        let raw = encode_value(Firmware::Px4, -5.0, t);
        assert_eq!(raw.to_bits(), (-5i32) as u32);
        assert_eq!(decode_value(Firmware::Px4, raw, t), -5.0);
        assert_eq!(encode_value(Firmware::ArduPlane, 1234.0, t), 1234.0);
        assert_eq!(decode_value(Firmware::ArduPlane, 0.25, MavParamType::MAV_PARAM_TYPE_REAL32), 0.25);
    }

    #[test]
    fn reads_mission_planner_and_qgc_param_files() {
        let mp = "# comment\nARSPD_TYPE,2\nRTL_ALTITUDE 100.5\n\nLOG_BITMASK\t65535\n";
        assert_eq!(
            parse_param_file(mp).unwrap(),
            vec![("ARSPD_TYPE".into(), 2.0), ("RTL_ALTITUDE".into(), 100.5), ("LOG_BITMASK".into(), 65535.0),]
        );
        let qgc = "# Vehicle-Id\tComponent-Id\tName\tValue\tType\n1\t1\tARSPD_TYPE\t2\t2\n1\t1\tTRIM_THROTTLE\t45.0\t9\n";
        assert_eq!(parse_param_file(qgc).unwrap(), vec![("ARSPD_TYPE".into(), 2.0), ("TRIM_THROTTLE".into(), 45.0)]);
        assert!(parse_param_file("lowercase,1\n").is_err());
        assert!(parse_param_file("NAME,abc\n").is_err());
    }

    #[test]
    fn writes_sorted_shortest_round_trip_values() {
        let text = write_param_file(&[("Z_LAST".into(), 0.1f32 as f64), ("A_FIRST".into(), 3.0)]);
        assert_eq!(text, "A_FIRST,3\nZ_LAST,0.1\n");
        assert_eq!(parse_param_file(&text).unwrap()[1].1 as f32, 0.1f32);
    }
}
