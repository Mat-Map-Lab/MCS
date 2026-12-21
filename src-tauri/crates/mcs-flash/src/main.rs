//! mcs-flash: flash a flight controller from the command line, with the same code the app uses
//! (mcs-firmware). This file only reads arguments and prints.

use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use mcs_firmware::apj::Apj;
use mcs_firmware::bootloader::{self, Bootloader, FlashStage};
use mcs_firmware::dfu;
use mcs_firmware::dfu_usb;
use mcs_firmware::find::{self, Where};

const USAGE: &str = "\
mcs-flash: flash ArduPilot / PX4 firmware onto a flight controller over USB

Usage:
  mcs-flash <firmware.apj|.px4> [--port <name>] [--wait <seconds>]
  mcs-flash info <firmware.apj|.px4>
  mcs-flash identify [--port <name>] [--wait <seconds>]
  mcs-flash bootloader <board_bl.bin> [--wait <seconds>]
  mcs-flash ports

Without --port, mcs-flash waits for a board to be plugged in (or reset) and uses the port that
appears, or a port whose USB device names itself a bootloader (its USB name ends in -BL). Other
ports already there (a radio, a GPS) are never touched. A board with working firmware leaves its
bootloader at once and mcs-flash does not restart it: MCS's VEHICLE > Install Firmware does. Use
--port for any other board already in its bootloader.

bootloader: installs a bootloader through the STM32 chip's own DFU mode (hold the board's BOOT
button while plugging in its USB cable; USB 0483:DF11). Use ArduPilot's <board>_bl.bin
(firmware.ardupilot.org/Tools/Bootloaders). It is written at the start of flash and read back
and compared before the chip leaves DFU mode. DFU mode is built into the chip: if anything goes
wrong, run it again. On Windows the board's DFU mode needs the WinUSB driver (Zadig installs it).

mcs-flash never goes online: download the firmware first (firmware.ardupilot.org, or MCS's
VEHICLE > Install Firmware, which can download and flash in one step).

Nothing is written unless the file is for this board (board id) and fits its flash. The board
starts the new firmware only after its CRC of the whole flash matches the file's. If anything
stops the update after the erase (an error, Ctrl+C, a pulled cable), the board stays in its
bootloader: run mcs-flash again.

Options:
  --port <name>     the bootloader's serial port (e.g. COM7, /dev/ttyACM0)
  --wait <seconds>  how long to wait for the bootloader (default 60)

Exit: 0 done; 1 failed, nothing written (the board keeps its firmware); 2 bad arguments;
3 failed after the erase (the board waits in its bootloader: flash it again).";

/// An error for the user, and the exit code.
struct Fail(String, u8);

impl From<String> for Fail {
    fn from(e: String) -> Self {
        Fail(e, 1)
    }
}

struct Opts {
    pos: Vec<String>,
    port: Option<String>,
    wait: Duration,
}

fn parse_args(args: &[String]) -> Result<Opts, Fail> {
    let mut o = Opts {
        pos: Vec::new(),
        port: None,
        wait: Duration::from_secs(60),
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or_else(|| Fail(format!("{name} needs a value"), 2));
        match a.as_str() {
            "--port" => o.port = Some(value("--port")?),
            "--wait" => {
                let v = value("--wait")?;
                let s: u64 = v.parse().map_err(|_| Fail(format!("--wait {v}: not a number of seconds"), 2))?;
                o.wait = Duration::from_secs(s);
            }
            s if s.starts_with("--") => return Err(Fail(format!("unknown option {s}"), 2)),
            _ => o.pos.push(a.clone()),
        }
    }
    Ok(o)
}

fn describe(apj: &Apj) -> String {
    let mut s = format!("board id {}", apj.board_id);
    if let Some(n) = &apj.summary {
        s += &format!(" ({n})");
    }
    if let Some(g) = &apj.git_identity {
        s += &format!(", git {g}");
    }
    s += &format!(", {} bytes", apj.image.len());
    if apj.extf_image.is_some() {
        s += ", with an external flash image (not supported yet)";
    }
    s
}

fn find_bootloader(o: &Opts) -> Result<(String, Box<dyn bootloader::SerialPort>), Fail> {
    let place = match &o.port {
        Some(p) => {
            eprintln!("Looking for the bootloader on {p}...");
            Where::Port(p.clone())
        }
        None => {
            // Before the prompt: a board plugged in as soon as it shows must not count as one
            // that was already there.
            let ignore = find::port_names()?.into_iter().collect::<HashSet<_>>();
            eprintln!("Plug in the board now (or reset it), within {} s...", o.wait.as_secs());
            Where::NewPort { ignore }
        }
    };
    let (name, port) = find::wait_for_bootloader(&place, o.wait, &AtomicBool::new(false), &mut |n| eprintln!("  trying {n}"), &mut |_| false)?;
    Ok((name, port))
}

fn run(args: &[String]) -> Result<(), Fail> {
    let o = parse_args(args)?;
    match o.pos.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["ports"] => {
            for p in find::ports()? {
                match &p.usb_product {
                    Some(product) => println!("{}  {product}{}", p.name, if p.names_a_bootloader() { " (bootloader)" } else { "" }),
                    None => println!("{}", p.name),
                }
            }
            for d in dfu_usb::devices()? {
                let name = d.product.as_deref().unwrap_or("STM32").trim().to_string();
                println!("DFU: {name}{}", d.problem.map(|p| format!(" ({p})")).unwrap_or_default());
            }
            Ok(())
        }
        ["bootloader", file] => install_bootloader(file, &o),
        ["info", file] => {
            let apj = Apj::load(Path::new(file))?;
            println!("{}", describe(&apj));
            Ok(())
        }
        ["identify"] => {
            let (name, mut port) = find_bootloader(&o)?;
            let b = Bootloader::new(&mut port).identify().map_err(|e| format!("{name}: {e}"))?;
            println!(
                "{name}: board id {}, board rev {}, bootloader protocol {}, flash {} bytes, external flash {} bytes",
                b.board_id, b.board_rev, b.bl_rev, b.flash_size, b.extf_size
            );
            Ok(())
        }
        [file] => flash(file, &o),
        _ => Err(Fail(USAGE.into(), 2)),
    }
}

fn flash(file: &str, o: &Opts) -> Result<(), Fail> {
    flash_apj(&Apj::load(Path::new(file))?, o)
}

fn flash_apj(apj: &Apj, o: &Opts) -> Result<(), Fail> {
    eprintln!("Firmware: {}", describe(apj));
    let (name, mut port) = find_bootloader(o)?;
    eprintln!("Bootloader on {name}");
    let mut last_tenth = None;
    let r = bootloader::flash(&mut port, apj, &AtomicBool::new(false), &mut |stage, done, total| match stage {
        FlashStage::Identify => eprintln!("Checking the board..."),
        FlashStage::Erase => eprintln!("Erasing (up to 30 s)..."),
        FlashStage::Program if total > 0 => {
            let tenth = done * 10 / total;
            if last_tenth != Some(tenth) {
                last_tenth = Some(tenth);
                eprint!("\rWriting {:>3}%", tenth * 10);
                let _ = std::io::stderr().flush();
                if done == total {
                    eprintln!();
                }
            }
        }
        FlashStage::Program => {}
        FlashStage::Verify => eprintln!("Verifying..."),
        FlashStage::Boot => eprintln!("Starting the new firmware..."),
    });
    match r {
        Ok(b) => {
            println!("Done: board id {} on {name} flashed and verified.", b.board_id);
            Ok(())
        }
        Err(f) => Err(Fail(f.message, if f.erased { 3 } else { 1 })),
    }
}

fn install_bootloader(file: &str, o: &Opts) -> Result<(), Fail> {
    let image = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    dfu::check_image(&image).map_err(|e| format!("{file}: {e}"))?;
    eprintln!("Bootloader: {file}, {} bytes", image.len());
    eprintln!(
        "Put the board in DFU mode now (hold BOOT while plugging it in), within {} s...",
        o.wait.as_secs()
    );
    let start = Instant::now();
    loop {
        let found = dfu_usb::devices()?;
        if let Some(p) = found.iter().find_map(|d| d.problem.clone()) {
            return Err(p.into());
        }
        if !found.is_empty() {
            break;
        }
        if start.elapsed() > o.wait {
            return Err("No board in DFU mode appeared. Nothing was written.".to_string().into());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let (mut usb, target) = dfu_usb::open()?;
    let mut last_tenth = None;
    let r = dfu::install(&mut usb, &target, &image, &AtomicBool::new(false), &mut |stage, done, total| match stage {
        FlashStage::Identify => eprintln!("Checking the chip..."),
        FlashStage::Erase => eprintln!("Erasing the start of flash..."),
        FlashStage::Program | FlashStage::Verify if total > 0 => {
            let tenth = (stage == FlashStage::Verify, done * 10 / total);
            if last_tenth != Some(tenth) {
                last_tenth = Some(tenth);
                eprint!("\r{} {:>3}%", if tenth.0 { "Reading back" } else { "Writing" }, tenth.1 * 10);
                let _ = std::io::stderr().flush();
                if done == total {
                    eprintln!();
                }
            }
        }
        FlashStage::Program | FlashStage::Verify => {}
        FlashStage::Boot => eprintln!("Starting the bootloader..."),
    });
    match r {
        Ok(()) => {
            // The chip may leave DFU mode without a word (it disconnects to start the bootloader):
            // what is known is that the bytes match. The bootloader's port is likely there already,
            // so it is named, not waited for.
            println!(
                "Done: bootloader written, read back and matched. Now flash the firmware: mcs-flash --port <port> <firmware.apj>, \
                 with the board's port from mcs-flash ports. If it has none, unplug the board and plug it in again (without BOOT)."
            );
            Ok(())
        }
        Err(f) => Err(Fail(f.message, if f.erased { 3 } else { 1 })),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail(msg, code)) => {
            eprintln!("\n{msg}");
            ExitCode::from(code)
        }
    }
}
