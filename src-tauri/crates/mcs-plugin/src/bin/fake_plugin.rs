//! A stand-in plugin for mcs-plugin's tests: `fake_plugin <what>`.
//!
//! * `hello`: two stdout lines, one stderr line, then $FAKE_PLUGIN_GREETING, exit 0
//! * `fail`: an error on stderr, exit 3
//! * `hang`: prints "waiting", then sleeps far longer than any test's time limit
//! * `flood <n>`: prints n numbered lines as fast as it can, exit 0

use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("hello") => {
            println!("step 1");
            eprintln!("a warning");
            println!("step 2");
            println!("{}", std::env::var("FAKE_PLUGIN_GREETING").unwrap_or_default());
        }
        Some("fail") => {
            eprintln!("ERROR: no terrain");
            std::process::exit(3);
        }
        Some("hang") => {
            println!("waiting");
            std::io::stdout().flush().unwrap();
            std::thread::sleep(std::time::Duration::from_secs(600));
        }
        Some("flood") => {
            let n: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
            let mut out = std::io::stdout().lock();
            for i in 0..n {
                writeln!(out, "line {i}").unwrap();
            }
        }
        _ => {
            eprintln!("usage: fake_plugin hello|fail|hang|flood <n>");
            std::process::exit(2);
        }
    }
}
