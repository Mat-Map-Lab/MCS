//! List a vehicle's onboard logs, and time downloading one with MAVLink's log messages and with
//! MAVLink FTP. Reads only (the vehicle must be disarmed).
//!
//!   cargo run --release -p mcs-vehicle --example log_download -- serial:COM11:115200            (list)
//!   cargo run --release -p mcs-vehicle --example log_download -- serial:COM11:115200 3 out.bin  (download log 3)
//!   … 3 out.bin /APM/LOGS/00000003.BIN                            (and the same file over FTP, compared)

use std::io::BufWriter;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use mcs_vehicle::ftp::Ftp;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::log_download::LogDownload;

const USAGE: &str = "usage: log_download <serial:COM3:115200 | tcp:host:port | udp:port> [log] [file] [ftp path]";

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let hub = Hub::new(|_| {});
    hub.connect(args.first().and_then(|s| LinkConfig::parse(s)).ok_or(USAGE)?)?;
    let start = Instant::now();
    let sysid = loop {
        if let Some(id) = hub.vehicle_ids().first() {
            break *id;
        }
        if start.elapsed() > Duration::from_secs(15) {
            return Err("no vehicle heard".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    println!("vehicle {sysid}: {:?}, armed: {}", hub.firmware_of(sysid), hub.is_armed(sysid));
    let cancel = AtomicBool::new(false);
    let mut d = LogDownload::new(&hub, hub.link_id(), sysid, &cancel)?;
    let t = Instant::now();
    let logs = d.list()?;
    println!("{} logs listed in {:.2} s", logs.len(), t.elapsed().as_secs_f32());
    let (Some(id), Some(file)) = (args.get(1), args.get(2)) else {
        for l in &logs {
            println!("  {:4}  {:>11} bytes  {:?}", l.id, l.size, l.time_utc);
        }
        return Ok(());
    };
    let log = logs.iter().find(|l| l.id.to_string() == *id).ok_or("no such log")?;
    let report = |how: &str, bytes: u64, t: Instant| {
        let s = t.elapsed().as_secs_f64();
        println!("{how}: {bytes} bytes in {s:.2} s = {:.1} kB/s", bytes as f64 / 1000.0 / s);
    };
    let t = Instant::now();
    let mut out = BufWriter::with_capacity(1 << 20, std::fs::File::create(file).map_err(|e| e.to_string())?);
    let n = d.download(log, &mut out, &|_, _| {})?;
    report("log messages", n, t);
    drop((out, d));
    let Some(path) = args.get(3) else { return Ok(()) };
    let (compid, _) = hub.vehicle_target(sysid)?;
    let t = Instant::now();
    let data = Ftp::new(&hub, sysid, compid).read(path, &|_, _| {})?;
    report("MAVLink FTP", data.len() as u64, t);
    let same = std::fs::read(file).map_err(|e| e.to_string())? == data;
    println!("the two copies are {}", if same { "the same" } else { "DIFFERENT" });
    Ok(())
}
