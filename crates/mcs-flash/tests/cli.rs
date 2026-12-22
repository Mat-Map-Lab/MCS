//! mcs-flash as a user runs it: files in a scratch folder, exit codes, messages. No serial port
//! is opened (the protocol is tested against a fake bootloader in mcs-firmware).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mcs-flash-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mcs-flash")).current_dir(dir).args(args).output().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn base64(data: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

fn write_apj(dir: &Path, name: &str, image: &[u8]) {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut z, image).unwrap();
    let json = format!(
        r#"{{"board_id": 140, "summary": "CubeOrange", "version": "4.6.2", "image_size": {}, "image": "{}"}}"#,
        image.len(),
        base64(&z.finish().unwrap())
    );
    std::fs::write(dir.join(name), json).unwrap();
}

#[test]
fn info_describes_the_file() {
    let d = scratch("info");
    write_apj(&d, "fw.apj", &[7u8; 1000]);
    let o = run(&d, &["info", "fw.apj"]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    assert!(out.contains("board id 140 (CubeOrange)") && out.contains("1000 bytes"), "{out}");
}

#[test]
fn exit_codes() {
    let d = scratch("exit");
    assert_eq!(run(&d, &["--bogus"]).status.code(), Some(2));
    assert_eq!(run(&d, &["a.apj", "b.apj"]).status.code(), Some(2));
    assert_eq!(run(&d, &["--wait", "soon", "a.apj"]).status.code(), Some(2));
    let o = run(&d, &["info", "missing.apj"]);
    assert_eq!(o.status.code(), Some(1));
    std::fs::write(d.join("bad.apj"), "{}").unwrap();
    let o = run(&d, &["bad.apj", "--wait", "0"]);
    assert_eq!(o.status.code(), Some(1), "a bad file fails before any port is touched");
    assert!(text(&o.stderr).contains("board_id"), "{}", text(&o.stderr));
    // A file that isn't a bootloader is refused before any USB device is looked for.
    let o = run(&d, &["bootloader", "bad.apj", "--wait", "0"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stderr).contains("_bl.bin"), "{}", text(&o.stderr));
    std::fs::write(d.join("bl.hex"), ":020000040800F2\n").unwrap();
    let o = run(&d, &["bootloader", "bl.hex", "--wait", "0"]);
    assert!(text(&o.stderr).contains("Intel HEX"), "{}", text(&o.stderr));
    let o = run(&d, &["--help"]);
    assert!(o.status.success() && text(&o.stdout).contains("mcs-flash"));
    assert!(text(&o.stdout).contains("DFU mode"));
}

/// The tool never goes online (user decision): no dependency on the gate for outside requests,
/// mcs-net, directly or through mcs-firmware (whose downloads are its optional `net` feature).
#[test]
fn never_depends_on_the_network_crate() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let own = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(!own.contains("mcs-net"), "mcs-flash depends on mcs-net");
    assert!(
        own.contains("mcs-firmware = { path = \"../mcs-firmware\" }"),
        "mcs-flash turns on a mcs-firmware feature: {own}"
    );
    let firmware = std::fs::read_to_string(dir.join("../mcs-firmware/Cargo.toml")).unwrap();
    let line = firmware.lines().find(|l| l.starts_with("mcs-net")).unwrap();
    assert!(line.contains("optional = true"), "mcs-firmware's mcs-net must stay optional: {line}");
    assert!(!firmware.contains("default = ["), "mcs-firmware has default features: `net` must stay opt-in");
}
