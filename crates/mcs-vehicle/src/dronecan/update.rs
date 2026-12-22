//! DroneCAN firmware updates: the image (a `.bin`, or an ArduPilot `.apj`), where a newer one is
//! published, and the update itself.
//!
//! The update (DroneCAN file transfer, as Mission Planner does it): MCS serves the image as
//! `fw.bin` (and `fw.bi`, for bootloaders that cut the last character), asks the node to
//! BeginFirmwareUpdate from MCS's node, and answers its file.Read requests (256 bytes each) until
//! it has read the whole file; the node then restarts into the new firmware. A node already
//! running the same image (the CRC-64 in the image's app descriptor equals the node's
//! `image_crc`) is left alone.
//!
//! Published firmware: CubePilot's server for `com.cubepilot.*` / `com.hex.*` nodes
//! (`<server>/<name>/<hw version>/firmware.bin`), else ArduPilot's firmware manifest (AP_Periph
//! builds whose platform ends the node's name, e.g. `org.ardupilot.MatekL431-GPS`), cached a day in
//! `%LOCALAPPDATA%\MCS\firmware`.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mcs_net::{self as net, Service};
use serde::Serialize;

use super::codec::Value;
use super::session::{CanMode, CanUpdatePhase, CanUpdateState, Session};

/// The app descriptor signatures AP_Periph images carry (two byte orders), followed by the
/// image CRC-64.
const APP_DESCRIPTORS: [[u8; 8]; 2] = [
    [0xd7, 0xe4, 0xf7, 0xba, 0xd0, 0x0f, 0x9b, 0xee],
    [0x40, 0xa2, 0xe4, 0xf1, 0x64, 0x68, 0x91, 0x06],
];
/// Largest image accepted.
const MAX_IMAGE: u64 = 16 << 20;

/// The image CRC-64 from the app descriptor, if the image has one.
pub fn image_crc(image: &[u8]) -> Option<u64> {
    for sig in APP_DESCRIPTORS {
        if let Some(pos) = image.windows(8).position(|w| w == sig) {
            let b = image.get(pos + 8..pos + 16)?;
            return Some(u64::from_le_bytes(b.try_into().ok()?));
        }
    }
    None
}

/// The firmware image in a file: a `.bin` as it is, an `.apj` (JSON, the image zlib-compressed
/// and base64-encoded in `image`) unpacked.
pub fn load_image(path: &Path) -> Result<Vec<u8>, String> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("apj")) {
        return apj_image(&data).map_err(|e| format!("{}: {e}", path.display()));
    }
    if data.is_empty() {
        return Err(format!("{} is empty", path.display()));
    }
    Ok(data)
}

/// The image in an `.apj` (shared with flight-controller flashing: `mcs_firmware::apj`).
pub fn apj_image(data: &[u8]) -> Result<Vec<u8>, String> {
    mcs_firmware::apj::Apj::parse(data).map(|a| a.image)
}

/// The service a firmware address belongs to: CubePilot's server, else ArduPilot's (the offers
/// come from [`find_update`]; the gate refuses any other host).
fn firmware_service(url: &str) -> Service {
    if net::host_of(url).is_some_and(|h| Service::CubePilotFirmware.info().hosts.contains(&h.as_str())) {
        Service::CubePilotFirmware
    } else {
        Service::ArduPilotFirmware
    }
}

pub fn download(url: &str) -> Result<Vec<u8>, String> {
    let data = net::get(firmware_service(url), url)
        .limit(MAX_IMAGE)
        .bytes()
        .map_err(|e| format!("{url}: {e}"))?;
    if url.to_ascii_lowercase().ends_with(".apj") {
        apj_image(&data)
    } else {
        Ok(data)
    }
}

/// Published firmware for a node.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct CanFirmwareOffer {
    pub url: String,
    /// "4.7.3", or the server's name when it gives no version.
    pub version: String,
    /// "CubePilot" or "ArduPilot".
    pub source: String,
}

/// One AP_Periph build in ArduPilot's manifest.
#[derive(Debug, Clone)]
pub struct PeriphBuild {
    pub platform: String,
    pub git_sha: String,
    pub url: String,
    pub version: String,
    /// "OFFICIAL", "BETA", "DEV".
    pub release: String,
}

/// The AP_Periph `.bin` builds of a manifest (`manifest.json`, already unpacked), read as a
/// stream (`mcs_firmware::manifest`).
pub fn periph_builds(json: impl Read) -> Result<Vec<PeriphBuild>, String> {
    let mut out = Vec::new();
    mcs_firmware::manifest::scan(json, &mut |e| keep_periph(e, &mut out))?;
    Ok(out)
}

fn keep_periph(e: mcs_firmware::manifest::Entry, out: &mut Vec<PeriphBuild>) {
    if e.vehicletype == "AP_Periph" && e.format == "bin" && e.mav_type == "CAN_PERIPHERAL" {
        out.push(PeriphBuild {
            platform: e.platform,
            git_sha: e.git_sha,
            url: e.url,
            version: e.version,
            release: e.release,
        });
    }
}

/// The AP_Periph builds of ArduPilot's manifest (cached a day; `mcs_firmware::manifest::with_cached`).
pub fn manifest() -> Result<Vec<PeriphBuild>, String> {
    mcs_firmware::manifest::with_cached(|list| {
        let mut out = Vec::new();
        list.scan(&mut |e| keep_periph(e, &mut out))?;
        Ok(out)
    })
}

/// The AP_Periph build for a node name (its platform ends the name), of release `release`.
pub fn periph_build_for<'a>(builds: &'a [PeriphBuild], name: &str, release: &str) -> Option<&'a PeriphBuild> {
    builds
        .iter()
        .filter(|b| b.release == release && !b.platform.is_empty() && name.ends_with(&b.platform))
        .max_by_key(|b| b.platform.len())
}

/// Published firmware for node `name` (hardware version `hw`, "2.1"), the beta when `beta`.
pub fn find_update(name: &str, hw: &str, beta: bool) -> Result<Option<CanFirmwareOffer>, String> {
    if name.contains("com.cubepilot.") || name.contains("com.hex.") {
        let server = if beta {
            "https://firmware.cubepilot.org/UAVCAN/beta/"
        } else {
            "https://firmware.cubepilot.org/UAVCAN/"
        };
        let hw = hw.parse::<f64>().map(|v| format!("{v:.1}")).unwrap_or_else(|_| hw.to_string());
        let url = format!("{server}{name}/{hw}/firmware.bin");
        if net::exists(Service::CubePilotFirmware, &url).is_ok() {
            return Ok(Some(CanFirmwareOffer {
                url,
                version: if beta { "beta".into() } else { "latest".into() },
                source: "CubePilot".into(),
            }));
        }
    }
    let builds = manifest()?;
    Ok(
        periph_build_for(&builds, name, if beta { "BETA" } else { "OFFICIAL" }).map(|b| CanFirmwareOffer {
            url: b.url.clone(),
            version: b.version.clone(),
            source: "ArduPilot".into(),
        }),
    )
}

/// Nodes with newer official AP_Periph firmware than they run: node id → version.
pub fn updates_available(builds: &[PeriphBuild], nodes: &[(u8, String, String, Option<u32>)]) -> HashMap<u8, String> {
    nodes
        .iter()
        .filter_map(|(id, name, _, commit)| {
            let b = periph_build_for(builds, name, "OFFICIAL")?;
            let commit = format!("{:08x}", (*commit)?);
            (!b.git_sha.to_ascii_lowercase().starts_with(&commit)).then(|| (*id, b.version.clone()))
        })
        .collect()
}

/// Update node `node` with `image` (shown as `label`), reporting through the session's update
/// state. Blocks until done, failed or cancelled.
pub fn run(session: &Session, node: u8, image: Arc<Vec<u8>>, label: &str, cancel: &AtomicBool) -> Result<(), String> {
    let total = image.len() as u64;
    let report = |phase: CanUpdatePhase, sent: u64, message: Option<String>| {
        session.set_update(Some(CanUpdateState {
            node,
            file: label.to_string(),
            phase,
            sent,
            total,
            message,
        }));
    };
    let fail = |phase: CanUpdatePhase, msg: String| -> Result<(), String> {
        report(phase, 0, Some(msg.clone()));
        Err(msg)
    };
    let (info, node_crc) = session.node(node).ok_or_else(|| format!("node {node} is not on the bus"))?;
    if let (Some(a), Some(b)) = (image_crc(&image), node_crc)
        && a == b
    {
        report(
            CanUpdatePhase::AlreadyCurrent,
            total,
            Some(format!("Node {node} already runs this firmware (CRC {a:016X}).")),
        );
        return Ok(());
    }
    session.serve_file("fw.bin", image.clone());
    session.serve_file("fw.bi", image.clone());
    report(CanUpdatePhase::Starting, 0, None);
    if info.mode != CanMode::SoftwareUpdate {
        let req = Value::record([
            ("source_node_id", Value::UInt(session.local_node() as u64)),
            ("image_file_remote_path", Value::record([("path", Value::bytes(b"fw.bin"))])),
        ]);
        match session.call(node, "uavcan.protocol.file.BeginFirmwareUpdate", &req, Duration::from_secs(1), 5) {
            Ok(r) => {
                let err = r.get("error").and_then(Value::as_u64).unwrap_or(0);
                if err != 0 && err != 2 {
                    let why = r
                        .get("optional_error_message")
                        .and_then(Value::as_text)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| format!("error {err}"));
                    return fail(CanUpdatePhase::Failed, format!("Node {node} refused the update: {why}"));
                }
            }
            Err(e) => return fail(CanUpdatePhase::Failed, format!("Node {node} did not start the update: {e}")),
        }
    }
    let started = Instant::now();
    let mut done_at: Option<Instant> = None;
    loop {
        std::thread::sleep(Duration::from_millis(100));
        if cancel.load(Ordering::Relaxed) {
            return fail(
                CanUpdatePhase::Cancelled,
                format!("Cancelled. Node {node} may wait in its bootloader: update it again."),
            );
        }
        if !session.is_running() {
            return fail(CanUpdatePhase::Failed, "DroneCAN disconnected".into());
        }
        let reads = session.update_reads().filter(|(n, _, _)| *n == node);
        match (reads, done_at) {
            (None, _) if started.elapsed() > Duration::from_secs(30) => {
                return fail(CanUpdatePhase::Failed, format!("Node {node} accepted the update but did not read the file."));
            }
            (None, _) => {}
            (Some((_, got, last)), None) => {
                if got >= total {
                    done_at = Some(Instant::now());
                    report(CanUpdatePhase::Restarting, total, None);
                } else if last.elapsed() > Duration::from_secs(20) {
                    return fail(CanUpdatePhase::Failed, format!("Node {node} stopped reading at {got} of {total} bytes."));
                } else {
                    report(CanUpdatePhase::Sending, got, None);
                }
            }
            (Some(_), Some(t)) => {
                // Back in its new firmware (or 60 s passed: the node may not report a mode).
                let back = session.node(node).is_some_and(|(n, _)| n.online && n.mode != CanMode::SoftwareUpdate);
                if back || t.elapsed() > Duration::from_secs(60) {
                    session.refresh_info(node);
                    report(
                        CanUpdatePhase::Done,
                        total,
                        Some(if back {
                            format!("Node {node} updated.")
                        } else {
                            format!("Sent; node {node} has not come back yet.")
                        }),
                    );
                    return Ok(());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_from_descriptor() {
        let mut img = vec![0u8; 100];
        img[40..48].copy_from_slice(&APP_DESCRIPTORS[1]);
        img[48..56].copy_from_slice(&0x1122_3344_5566_7788u64.to_le_bytes());
        assert_eq!(image_crc(&img), Some(0x1122_3344_5566_7788));
        assert_eq!(image_crc(&[0; 64]), None);
    }

    #[test]
    fn apj_unpacks() {
        use std::io::Write;
        let image: Vec<u8> = (0..=255).cycle().take(3000).collect();
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&image).unwrap();
        let z = z.finish().unwrap();
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut b64 = String::new();
        for c in z.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                b64.push(if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
            }
        }
        let apj = format!(r#"{{"board_id": 1, "image": "{b64}"}}"#);
        assert_eq!(apj_image(apj.as_bytes()).unwrap(), image);
    }

    #[test]
    fn manifest_stream_keeps_periph_bins() {
        let json = r#"{"format-version":"1.0.0","firmware":[
            {"vehicletype":"Copter","platform":"CubeOrange","format":"apj","mav-type":"QUADROTOR"},
            {"vehicletype":"AP_Periph","platform":"MatekL431-GPS","git-sha":"abcdef0123","url":"u1","format":"bin","mav-type":"CAN_PERIPHERAL","mav-firmware-version-type":"OFFICIAL","mav-firmware-version":"1.6.0"},
            {"vehicletype":"AP_Periph","platform":"MatekL431-GPS","format":"hex","mav-type":"CAN_PERIPHERAL"},
            {"vehicletype":"AP_Periph","platform":"L431-GPS","git-sha":"1111","url":"u2","format":"bin","mav-type":"CAN_PERIPHERAL","mav-firmware-version-type":"OFFICIAL","mav-firmware-version":"1.6.0"}
        ]}"#;
        let b = periph_builds(json.as_bytes()).unwrap();
        assert_eq!(b.len(), 2);
        // The longest platform that ends the name wins.
        assert_eq!(periph_build_for(&b, "org.ardupilot.MatekL431-GPS", "OFFICIAL").unwrap().url, "u1");
        assert!(periph_build_for(&b, "org.ardupilot.MatekL431-GPS", "BETA").is_none());
        let nodes = vec![
            (10, "org.ardupilot.MatekL431-GPS".to_string(), "1.0".to_string(), Some(0xabcdef01)),
            (11, "org.ardupilot.MatekL431-GPS".to_string(), String::new(), Some(0x12345678)),
        ];
        let up = updates_available(&b, &nodes);
        assert_eq!(up.get(&11).map(String::as_str), Some("1.6.0"));
        assert!(!up.contains_key(&10));
    }
}
