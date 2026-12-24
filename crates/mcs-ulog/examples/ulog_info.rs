//! What MCS reads from a PX4 log: `cargo run -p mcs-ulog --example ulog_info -- flight.ulg`.
use mcs_ulog::Log;

fn main() {
    for path in std::env::args().skip(1) {
        let t = std::time::Instant::now();
        let log = match Log::open(std::path::Path::new(&path)) {
            Ok(l) => l,
            Err(e) => {
                println!("{e}");
                continue;
            }
        };
        println!("== {path}: read in {:?}", t.elapsed());
        println!(
            "{:?} {:?} {:x?}, {:.1} s, start {:?}, skipped {} bytes, dropouts {} ms",
            log.info_text("sys_name"),
            log.info_text("ver_hw"),
            log.version(),
            log.duration(),
            log.start_utc_ms(),
            log.skipped(),
            log.dropped_ms()
        );
        for m in log.messages() {
            println!("  {} {} messages, {} fields", m.name, m.count, m.fields.len());
        }
        let params = log.params();
        let changed = params.iter().filter(|p| p.default.is_some_and(|d| d != p.value)).count();
        println!(
            "{} parameters ({changed} not default, {} changed)",
            params.len(),
            params.iter().filter(|p| p.first.is_some()).count()
        );
        for t in log.texts().iter().take(12) {
            println!("  {:8.2} {:?} {}", t.time, t.severity, t.text);
        }
        println!("nav states {:?}", log.nav_states().iter().map(|n| (n.time, n.state)).collect::<Vec<_>>());
        for p in log.paths(4000) {
            println!(
                "path {} ({}) {} points, from {:.5} {:.5} {:.1}",
                p.name,
                p.label,
                p.time.len(),
                p.lat[0],
                p.lon[0],
                p.alt[0]
            );
        }
        println!(
            "mission {:?}",
            log.mission_events().iter().map(|e| (e.time as i32, e.seq, e.command)).collect::<Vec<_>>()
        );
    }
}
