//! Saving on this PC what a vehicle sent, under names the vehicle chose (src-tauri/src/ftp.rs):
//! nothing lands outside the folder picked, no file is half replaced, none is replaced unasked.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Why a name from the vehicle can't be a file or folder on this PC, as one path part.
pub fn local_name_problem(name: &str) -> Option<&'static str> {
    let bad = |c: char| c < ' ' || r#"<>:"/\|?*"#.contains(c);
    if name.is_empty() || name.contains(bad) || name.ends_with(['.', ' ']) {
        return Some("not a name a file on this PC can have");
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let port = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"));
    let numbered = port.is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)));
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$");
    (device || numbered).then_some("a reserved name on Windows")
}

fn at(path: &Path) -> impl Fn(io::Error) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

/// Err unless `dest` is inside `root` and names no `..`, drive or device.
pub fn inside(root: &Path, dest: &Path) -> Result<(), String> {
    let bad = || format!("{} is outside the folder picked", dest.display());
    let rest = dest.strip_prefix(root).map_err(|_| bad())?;
    for c in rest.components() {
        let Component::Normal(name) = c else { return Err(bad()) };
        let name = name.to_string_lossy();
        if let Some(why) = local_name_problem(&name) {
            return Err(format!("{name}: {why}"));
        }
    }
    if rest.as_os_str().is_empty() { Err(bad()) } else { Ok(()) }
}

/// Make `dir` and the folders between it and `root` (inside it, as [`inside`] checked), each a
/// real folder: a link or junction among them is refused, whoever made it.
pub fn folders_inside(root: &Path, dir: &Path) -> Result<(), String> {
    let rest = dir.strip_prefix(root).map_err(|_| format!("{} is outside the folder picked", dir.display()))?;
    let mut now = root.to_path_buf();
    for c in rest.components() {
        now.push(c);
        match fs::create_dir(&now) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(at(&now)(e)),
            _ => {}
        }
        let meta = fs::symlink_metadata(&now).map_err(at(&now))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(format!("{}: a link or a file, not a folder: nothing is saved through it", now.display()));
        }
    }
    Ok(())
}

/// Write `data` to a new file beside `dest` (a name no one else has), then move it into place: a
/// failed write leaves the old file.
pub fn save_replacing(dest: &Path, data: &[u8]) -> Result<(), String> {
    static N: AtomicU32 = AtomicU32::new(0);
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(at(dir))?;
    }
    let name = dest.file_name().unwrap_or_default().to_string_lossy();
    let (part, mut f) = loop {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let part = dest.with_file_name(format!(".{name}.{}-{n}.part", std::process::id()));
        match File::create_new(&part) {
            Ok(f) => break (part, f),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(at(dest)(e)),
        }
    };
    let written = f.write_all(data).and_then(|()| f.sync_all());
    drop(f);
    let saved = written.and_then(|()| fs::rename(&part, dest));
    if saved.is_err() {
        let _ = fs::remove_file(&part);
    }
    saved.map_err(at(dest))
}

/// Write `data` to `dest` only if nothing is there (checked as it is created): false if so.
pub fn save_new(dest: &Path, data: &[u8]) -> Result<bool, String> {
    let mut f = match OpenOptions::new().write(true).create_new(true).open(dest) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(at(dest)(e)),
    };
    let written = f.write_all(data).and_then(|()| f.sync_all());
    drop(f);
    if written.is_err() {
        let _ = fs::remove_file(dest);
    }
    written.map(|()| true).map_err(at(dest))
}

/// Move the whole `part` to a free name in `folder` (`name.ext`, else `name (2).ext`, ...), never
/// over anything there: a name taken after it looked free means the next one.
pub fn publish(part: &Path, folder: &Path, name: &str, extension: &str) -> Result<PathBuf, String> {
    for n in 1u32.. {
        let more = if n == 1 { String::new() } else { format!(" ({n})") };
        let dest = folder.join(format!("{name}{more}.{extension}"));
        // Not `exists()`: a broken link counts as taken.
        if fs::symlink_metadata(&dest).is_ok() {
            continue;
        }
        match move_new(part, &dest) {
            Ok(()) => return Ok(dest),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(at(&dest)(e)),
        }
    }
    Err(format!("{}: no free name for {name}", folder.display()))
}

/// Rename `from` to `to` only if nothing is there (checked as it moves): `AlreadyExists` if so.
/// Windows' own call, declared here: `std::fs::rename` replaces, and a hard link (the other way)
/// doesn't exist on FAT and exFAT drives.
#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    const WRITE_THROUGH: u32 = 8;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both are zero-terminated and live through the call.
    match unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), WRITE_THROUGH) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

#[cfg(not(windows))]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    fs::remove_file(from)
}

/// The user's Documents folder, wherever Windows keeps it (OneDrive moves it).
#[cfg(windows)]
fn documents() -> Option<PathBuf> {
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::OsStringExt;
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: *mut c_void, path: *mut *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(p: *const c_void);
    }
    // FOLDERID_Documents
    const DOCUMENTS: Guid = Guid(0xfdd3_9ad0, 0x238f, 0x46af, [0xad, 0xb4, 0x6c, 0x85, 0x48, 0x03, 0x69, 0xc7]);
    let mut path = std::ptr::null_mut();
    // SAFETY: on success `path` is a zero-terminated string of the shell's, freed here once read.
    unsafe {
        let ok = SHGetKnownFolderPath(&DOCUMENTS, 0, std::ptr::null_mut(), &mut path) >= 0 && !path.is_null();
        let found = ok.then(|| {
            let len = (0..).take_while(|&i| *path.add(i) != 0).count();
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(path, len)))
        });
        CoTaskMemFree(path.cast());
        found
    }
}

#[cfg(not(windows))]
fn documents() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Documents"))
}

/// The logs folder when none is chosen: Documents\MCS\logs, or `MCS_TLOG_DIR` (a trial run, so
/// the user's own logs are never touched).
pub fn default_logs_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MCS_TLOG_DIR").filter(|d| !d.is_empty()) {
        return dir.into();
    }
    let base = documents().or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Documents")));
    base.unwrap_or_else(std::env::temp_dir).join("MCS").join("logs")
}

/// Open the file's folder with the file selected.
pub fn reveal(path: &Path) -> Result<(), String> {
    let failed = |_| format!("Could not show {}", path.display());
    fs::symlink_metadata(path).map_err(failed)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Quoted as Explorer wants it, not as Rust would; a file name can't hold a quote.
        let select = format!("/select,\"{}\"", path.display());
        std::process::Command::new("explorer.exe").raw_arg(select).spawn().map_err(failed)?;
    }
    #[cfg(not(windows))]
    std::process::Command::new("xdg-open")
        .arg(path.parent().unwrap_or(path))
        .spawn()
        .map_err(failed)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty folder of the test's own.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mcs-native-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names_this_pc_cannot_have() {
        for ok in ["1.BIN", "a b.txt", "COM10", "console.log", ".hidden", "lpt"] {
            assert_eq!(local_name_problem(ok), None, "{ok}");
        }
        for bad in [
            "", ".", "..", "a/b", "a\\b", "a:b", "x.", "x ", "CON", "con.txt", "NUL .txt", "com1", "LPT9.x", "COM¹", "a\nb",
        ] {
            assert!(local_name_problem(bad).is_some(), "{bad}");
        }
    }

    #[test]
    fn folder_downloads_stay_inside_the_folder() {
        let root = std::env::temp_dir().join("logs");
        let under = |parts: &[&str]| parts.iter().fold(root.clone(), |p, c| p.join(c));
        assert!(inside(&root, &under(&["APM", "1.BIN"])).is_ok());
        let outside = std::env::temp_dir().join("other").join("x");
        for bad in [
            under(&["..", "x"]),
            outside,
            root.clone(),
            under(&["a", "..", "..", "x"]),
            under(&["CON.txt"]),
            under(&["a:b"]),
            under(&["x."]),
        ] {
            assert!(inside(&root, &bad).is_err(), "{}", bad.display());
        }
    }

    #[test]
    fn folder_downloads_never_go_through_a_link() {
        let base = folder("link");
        let (root, elsewhere) = (base.join("picked"), base.join("elsewhere"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&elsewhere).unwrap();
        let link = root.join("APM");
        #[cfg(windows)] // a junction: no privilege needed, unlike a symbolic link
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&elsewhere)
            .output()
            .is_ok_and(|o| o.status.success());
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&elsewhere, &link).is_ok();
        assert!(made, "link made");
        assert!(folders_inside(&root, &root.join("APM").join("LOGS")).is_err());
        assert!(!elsewhere.join("LOGS").exists(), "nothing made through the link");
        folders_inside(&root, &root.join("real").join("LOGS")).unwrap();
        assert!(root.join("real").join("LOGS").is_dir());
        // The link first: removing the tree must not reach through it.
        let _ = fs::remove_dir(&link);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn saving_keeps_or_replaces_as_asked() {
        let dir = folder("save");
        let f = dir.join("a.bin");
        fs::write(&f, b"old").unwrap();
        assert!(!save_new(&f, b"new").unwrap(), "kept");
        assert_eq!(fs::read(&f).unwrap(), b"old");
        save_replacing(&f, b"new").unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"new");
        assert!(save_new(&dir.join("b.bin"), b"b").unwrap());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "no temporary file left");
        // A folder in the way: refused, and nothing left behind.
        fs::create_dir(dir.join("c")).unwrap();
        fs::write(dir.join("c").join("x"), b"x").unwrap();
        assert!(save_replacing(&dir.join("c"), b"new").is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn publish_never_replaces_a_file() {
        let dir = folder("publish");
        fs::write(dir.join("log 1.bin"), b"old").unwrap();
        let part = dir.join("log 1.part");
        fs::write(&part, b"new").unwrap();
        // The name was free when chosen, then taken.
        assert!(matches!(move_new(&part, &dir.join("log 1.bin")), Err(e) if e.kind() == ErrorKind::AlreadyExists));
        let dest = publish(&part, &dir, "log 1", "bin").unwrap();
        assert_eq!(dest, dir.join("log 1 (2).bin"));
        assert_eq!(fs::read(dir.join("log 1.bin")).unwrap(), b"old");
        assert_eq!(fs::read(&dest).unwrap(), b"new");
        assert!(!part.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn finds_documents() {
        assert!(documents().is_some_and(|d| d.is_absolute() && d.is_dir()));
    }
}
