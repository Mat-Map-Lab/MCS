//! Writing a file whole: beside it first, then moved into its place.

use std::io::Write;
use std::path::Path;

/// Write a file so that it is never left half written, not even by a crash of MCS. After a power cut the
/// new file may be empty: see [`write_synced`].
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, path)
}

/// Whether two names are of one file that is there.
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Whole and on the disk before it takes the old one's place: after a power cut there is one or the
/// other. Slower: for what can't be made again, such as a user's plans.
pub fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(format!(".{}.new", std::process::id()));
    let written = std::fs::File::create(&part)
        .and_then(|mut f| {
            f.write_all(bytes)?;
            f.sync_all()
        })
        .and_then(|()| std::fs::rename(&part, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// A file that must be new: `AlreadyExists` if there is one, even one made at this moment. On the disk
/// when it returns.
pub fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = std::fs::File::create_new(path)?;
    let written = f.write_all(bytes).and_then(|()| f.sync_all());
    drop(f);
    if written.is_err() {
        let _ = std::fs::remove_file(path);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_folder_then_over_the_old_file_and_nothing_left_beside() {
        let dir = std::env::temp_dir().join(format!("mcs-util-file-{}", std::process::id()));
        for (name, write) in [("whole", write_whole as fn(&Path, &[u8]) -> std::io::Result<()>), ("synced", write_synced)] {
            let file = dir.join(name).join("a.json");
            write(&file, b"old").unwrap();
            write(&file, b"new").unwrap();
            assert_eq!(std::fs::read(&file).unwrap(), b"new");
            assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        }
        let file = dir.join("new").join("a.json");
        write_new(&file, b"first").unwrap();
        assert_eq!(write_new(&file, b"second").unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&file).unwrap(), b"first");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
