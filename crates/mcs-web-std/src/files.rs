//! `std::fs` in memory. Files in [`KEPT`] are also in the browser's storage (a few MB in all), so
//! they are there on the next visit. Folders are only names: any can be written in.

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
#[cfg(not(target_arch = "wasm32"))]
use std::time::SystemTime;
#[cfg(target_arch = "wasm32")]
use web_time::SystemTime;

/// What is written here stays between visits.
pub const KEPT: &str = "/MCS/";
/// Where the files are that the user picked, and those to save. They may be named without having been
/// given: a plan remembers its file from the last visit.
pub const USERS: [&str; 2] = ["/picked", "/saved"];
/// Larger ones are downloads that can be made again: in memory only.
const KEPT_BYTES: usize = 1 << 20;
/// And so much of them in all: the oldest go first.
const MADE_AGAIN_BYTES: usize = 64 << 20;

type Bytes = Arc<Mutex<Vec<u8>>>;

#[derive(Clone)]
struct Entry {
    bytes: Bytes,
    modified: SystemTime,
}

type HandOver = Arc<dyn Fn(&Path, &[u8]) -> io::Result<()> + Send + Sync>;

#[derive(Default)]
struct Files {
    all: BTreeMap<PathBuf, Entry>,
    /// Gives the user a file of theirs.
    hand_over: Option<HandOver>,
    /// Downloads that can be made again, oldest first, and their bytes.
    made_again: VecDeque<(PathBuf, usize)>,
}

impl Files {
    fn forget(&mut self, path: &Path) {
        // Mostly a new one.
        if let Some(i) = self.made_again.iter().rposition(|m| m.0 == path) {
            self.made_again.remove(i);
        }
    }

    fn can_be_made_again(&mut self, path: &Path, bytes: usize, most: usize) {
        self.forget(path);
        self.made_again.push_back((path.into(), bytes));
        let mut all: usize = self.made_again.iter().map(|m| m.1).sum();
        while all > most
            && self.made_again.len() > 1
            && let Some((old, n)) = self.made_again.pop_front()
        {
            self.all.remove(&old);
            all -= n;
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn files() -> MutexGuard<'static, Files> {
    static FILES: std::sync::OnceLock<Mutex<Files>> = std::sync::OnceLock::new();
    lock(FILES.get_or_init(|| {
        let mut f = Files::default();
        for (path, text) in kept::all() {
            f.all.insert(
                path,
                Entry {
                    bytes: Arc::new(Mutex::new(text.into_bytes())),
                    modified: SystemTime::now(),
                },
            );
        }
        Mutex::new(f)
    }))
}

fn not_found(p: &Path) -> io::Error {
    io::Error::new(ErrorKind::NotFound, format!("{} is not there", p.display()))
}

/// `f` gives the user what was written to one of [`USERS`]: a page has no folder to save in, so it
/// is offered as a download. Whoever wrote it is told when that fails.
pub fn hand_over_with(f: impl Fn(&Path, &[u8]) -> io::Result<()> + Send + Sync + 'static) {
    files().hand_over = Some(Arc::new(f));
}

/// Not one that is given its own name once it is whole (`kept::write`, `write_whole`).
fn is_users(path: &Path) -> bool {
    let unfinished = path.extension().is_some_and(|e| e == "part" || e == "new");
    !unfinished && USERS.iter().any(|d| path.starts_with(d))
}

/// Put a file the user gave where it is found by its name. Not handed over: it is theirs already.
pub fn give(path: impl AsRef<Path>, bytes: Vec<u8>) {
    put(path.as_ref(), bytes);
}

/// A file was written: keep it, or hand it over.
fn written(path: &Path) -> io::Result<()> {
    let (bytes, hand_over) = {
        let f = files();
        let e = f.all.get(path).ok_or_else(|| not_found(path))?;
        (e.bytes.clone(), f.hand_over.clone())
    };
    let bytes = lock(&bytes).clone();
    if is_users(path) {
        let f = hand_over.ok_or_else(|| io::Error::new(ErrorKind::Unsupported, "nothing offers it as a download"))?;
        return f(path, &bytes);
    }
    if !path.starts_with(KEPT) {
        return Ok(());
    }
    if bytes.len() <= KEPT_BYTES
        && let Ok(text) = std::str::from_utf8(&bytes)
    {
        return kept::put(path, text);
    }
    files().can_be_made_again(path, bytes.len(), MADE_AGAIN_BYTES);
    Ok(())
}

fn put(path: &Path, bytes: Vec<u8>) {
    files().all.insert(
        path.into(),
        Entry {
            bytes: Arc::new(Mutex::new(bytes)),
            modified: SystemTime::now(),
        },
    );
}

pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = path.as_ref();
    let bytes = files().all.get(path).ok_or_else(|| not_found(path))?.bytes.clone();
    let out = lock(&bytes).clone();
    Ok(out)
}

pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|e| io::Error::new(ErrorKind::InvalidData, e))
}

pub fn write(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    put(path.as_ref(), bytes.as_ref().to_vec());
    written(path.as_ref())
}

pub fn remove_file(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    let mut f = files();
    f.all.remove(path).ok_or_else(|| not_found(path))?;
    f.forget(path);
    drop(f);
    kept::remove(path);
    Ok(())
}

pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (from.as_ref(), to.as_ref());
    let mut f = files();
    let e = f.all.remove(from).ok_or_else(|| not_found(from))?;
    f.all.insert(to.into(), e);
    f.forget(from);
    drop(f);
    // Kept under its new name first: a page can be closed at any moment.
    let done = written(to);
    kept::remove(from);
    done
}

pub fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<u64> {
    let bytes = read(from)?;
    write(to, &bytes)?;
    Ok(bytes.len() as u64)
}

/// A copy, as there are no links; only where nothing is yet.
pub fn hard_link(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    if metadata(&to).is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    copy(from, to).map(drop)
}

pub fn create_dir(_: impl AsRef<Path>) -> io::Result<()> {
    Ok(())
}

pub fn create_dir_all(_: impl AsRef<Path>) -> io::Result<()> {
    Ok(())
}

pub fn remove_dir(_: impl AsRef<Path>) -> io::Result<()> {
    Ok(())
}

pub fn remove_dir_all(dir: impl AsRef<Path>) -> io::Result<()> {
    let dir = dir.as_ref();
    let inside: Vec<_> = files().all.keys().filter(|p| p.starts_with(dir)).cloned().collect();
    inside.iter().try_for_each(remove_file)
}

pub fn exists(path: impl AsRef<Path>) -> io::Result<bool> {
    Ok(metadata(path).is_ok())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileType {
    dir: bool,
}

impl FileType {
    pub fn is_dir(&self) -> bool {
        self.dir
    }
    pub fn is_file(&self) -> bool {
        !self.dir
    }
    pub fn is_symlink(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone)]
pub struct Metadata {
    len: u64,
    dir: bool,
    modified: SystemTime,
}

#[allow(clippy::len_without_is_empty, reason = "as std's")]
impl Metadata {
    pub fn len(&self) -> u64 {
        self.len
    }
    pub fn is_dir(&self) -> bool {
        self.dir
    }
    pub fn is_file(&self) -> bool {
        !self.dir
    }
    pub fn file_type(&self) -> FileType {
        FileType { dir: self.dir }
    }
    pub fn modified(&self) -> io::Result<SystemTime> {
        Ok(self.modified)
    }
}

pub fn metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    let path = path.as_ref();
    let f = files();
    if let Some(e) = f.all.get(path) {
        return Ok(Metadata {
            len: lock(&e.bytes).len() as u64,
            dir: false,
            modified: e.modified,
        });
    }
    let inside = f.all.iter().find(|(p, _)| p.starts_with(path)).ok_or_else(|| not_found(path))?;
    Ok(Metadata {
        len: 0,
        dir: true,
        modified: inside.1.modified,
    })
}

pub fn symlink_metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    metadata(path)
}

#[derive(Debug, Clone)]
pub struct DirEntry(PathBuf);

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.0.clone()
    }
    pub fn file_name(&self) -> std::ffi::OsString {
        self.0.file_name().unwrap_or_default().into()
    }
    pub fn metadata(&self) -> io::Result<Metadata> {
        metadata(&self.0)
    }
    pub fn file_type(&self) -> io::Result<FileType> {
        Ok(self.metadata()?.file_type())
    }
}

pub type ReadDir = std::vec::IntoIter<io::Result<DirEntry>>;

pub fn read_dir(dir: impl AsRef<Path>) -> io::Result<ReadDir> {
    let dir = dir.as_ref();
    let mut names: Vec<PathBuf> = files()
        .all
        .keys()
        .filter_map(|p| Some(dir.join(p.strip_prefix(dir).ok()?.components().next()?)))
        .collect();
    names.dedup();
    if names.is_empty() {
        return Err(not_found(dir));
    }
    Ok(names.into_iter().map(|p| Ok(DirEntry(p))).collect::<Vec<_>>().into_iter())
}

/// An open file. What was written is kept, and handed over, when it is closed.
#[derive(Debug)]
pub struct File {
    path: PathBuf,
    bytes: Bytes,
    at: Mutex<u64>,
    append: bool,
    changed: std::sync::atomic::AtomicBool,
}

impl File {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        OpenOptions::new().read(true).open(path)
    }

    pub fn create(path: impl AsRef<Path>) -> io::Result<Self> {
        OpenOptions::new().write(true).create(true).truncate(true).open(path)
    }

    pub fn create_new(path: impl AsRef<Path>) -> io::Result<Self> {
        OpenOptions::new().write(true).create_new(true).open(path)
    }

    pub fn metadata(&self) -> io::Result<Metadata> {
        metadata(&self.path)
    }

    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            path: self.path.clone(),
            bytes: self.bytes.clone(),
            at: Mutex::new(*lock(&self.at)),
            append: self.append,
            changed: false.into(),
        })
    }

    pub fn set_len(&self, len: u64) -> io::Result<()> {
        lock(&self.bytes).resize(len as usize, 0);
        self.changed.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    pub fn sync_all(&self) -> io::Result<()> {
        if self.changed.swap(false, std::sync::atomic::Ordering::Relaxed) {
            written(&self.path)?;
        }
        Ok(())
    }

    pub fn sync_data(&self) -> io::Result<()> {
        self.sync_all()
    }
}

/// There are no programs in a page to write to it.
#[cfg(target_arch = "wasm32")]
impl From<File> for std::process::Stdio {
    fn from(_: File) -> Self {
        Self::null()
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = self.sync_all();
    }
}

impl Read for &File {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut at = lock(&self.at);
        let bytes = lock(&self.bytes);
        let n = bytes.get(*at as usize..).unwrap_or_default().read(buf)?;
        *at += n as u64;
        Ok(n)
    }
}

impl Write for &File {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut at = lock(&self.at);
        let mut bytes = lock(&self.bytes);
        let start = if self.append { bytes.len() } else { *at as usize };
        let end = start + buf.len();
        if bytes.len() < end {
            bytes.resize(end, 0);
        }
        bytes.get_mut(start..end).ok_or(io::ErrorKind::InvalidInput)?.copy_from_slice(buf);
        *at = end as u64;
        self.changed.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for &File {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let mut at = lock(&self.at);
        let len = lock(&self.bytes).len() as i64;
        let to = match to {
            SeekFrom::Start(n) => n as i64,
            SeekFrom::End(n) => len + n,
            SeekFrom::Current(n) => *at as i64 + n,
        };
        *at = u64::try_from(to).map_err(|_| io::Error::from(ErrorKind::InvalidInput))?;
        Ok(*at)
    }
}

impl Read for File {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        (&*self).read(buf)
    }
}

impl Write for File {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (&*self).write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for File {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        (&*self).seek(to)
    }
}

#[derive(Debug, Clone, Default)]
#[allow(clippy::struct_excessive_bools, reason = "as std's")]
pub struct OpenOptions {
    append: bool,
    create: bool,
    create_new: bool,
    truncate: bool,
}

impl OpenOptions {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn read(&mut self, _: bool) -> &mut Self {
        self
    }
    pub fn write(&mut self, _: bool) -> &mut Self {
        self
    }
    pub fn append(&mut self, on: bool) -> &mut Self {
        self.append = on;
        self
    }
    pub fn create(&mut self, on: bool) -> &mut Self {
        self.create = on;
        self
    }
    pub fn create_new(&mut self, on: bool) -> &mut Self {
        self.create_new = on;
        self
    }
    pub fn truncate(&mut self, on: bool) -> &mut Self {
        self.truncate = on;
        self
    }

    pub fn open(&self, path: impl AsRef<Path>) -> io::Result<File> {
        let path = path.as_ref();
        let there = files().all.contains_key(path);
        if there && self.create_new {
            return Err(ErrorKind::AlreadyExists.into());
        }
        if !there && !self.create && !self.create_new {
            return Err(not_found(path));
        }
        let fresh = !there || self.truncate;
        if fresh {
            put(path, Vec::new());
        }
        let bytes = files().all.get(path).ok_or_else(|| not_found(path))?.bytes.clone();
        Ok(File {
            path: path.into(),
            bytes,
            at: Mutex::new(0),
            append: self.append,
            changed: fresh.into(),
        })
    }
}

/// The browser's storage: an entry for each file, by its path.
#[cfg(target_arch = "wasm32")]
mod kept {
    use std::io;
    use std::path::{Path, PathBuf};

    /// The web demo has its own (`data-mcs`): both pages can be on one site, and trying the demo must
    /// not change what the user planned.
    fn prefix() -> &'static str {
        let page = web_sys::window().and_then(|w| w.document()?.document_element()?.get_attribute("data-mcs"));
        if page.as_deref() == Some("demo") { "mcs-demo:" } else { "mcs:" }
    }

    fn storage() -> Option<web_sys::Storage> {
        // Turned off in some browsers: then nothing is kept.
        web_sys::window()?.local_storage().ok()?
    }

    fn key(path: &Path) -> String {
        format!("{}{}", prefix(), path.display())
    }

    pub fn all() -> Vec<(PathBuf, String)> {
        let Some(s) = storage() else { return Vec::new() };
        let prefix = prefix();
        let keys = (0..s.length().unwrap_or(0)).filter_map(|i| s.key(i).ok()?);
        keys.filter_map(|k| Some((k.strip_prefix(prefix)?.into(), s.get_item(&k).ok()??))).collect()
    }

    pub fn put(path: &Path, text: &str) -> io::Result<()> {
        let kept = storage().and_then(|s| s.set_item(&key(path), text).ok());
        kept.ok_or_else(|| io::Error::new(io::ErrorKind::StorageFull, "the browser's storage is full or turned off"))
    }

    pub fn remove(path: &Path) {
        if let Some(s) = storage() {
            let _ = s.remove_item(&key(path));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod kept {
    use std::io;
    use std::path::{Path, PathBuf};

    pub fn all() -> Vec<(PathBuf, String)> {
        Vec::new()
    }
    pub fn put(_: &Path, _: &str) -> io::Result<()> {
        Ok(())
    }
    pub fn remove(_: &Path) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_as_on_a_disk() {
        write("/a/b/one.txt", "one").unwrap();
        rename("/a/b/one.txt", "/a/two.txt").unwrap();
        assert!(read("/a/b/one.txt").is_err());
        assert_eq!(read_to_string("/a/two.txt").unwrap(), "one");
        write("/a/c/three.txt", "3").unwrap();
        let names: Vec<_> = read_dir("/a").unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["c", "two.txt"]);
        assert!(metadata("/a/c").unwrap().is_dir());
        remove_dir_all("/a").unwrap();
        assert!(metadata("/a").is_err());
    }

    #[test]
    fn the_oldest_downloads_go_first() {
        let mut f = Files::default();
        for (name, bytes) in [("a", 4), ("b", 4), ("a", 5), ("c", 4)] {
            f.all.insert(
                name.into(),
                Entry {
                    bytes: Bytes::default(),
                    modified: SystemTime::now(),
                },
            );
            f.can_be_made_again(Path::new(name), bytes, 10);
        }
        assert!(f.all.keys().eq([Path::new("a"), Path::new("c")]));
        f.can_be_made_again(Path::new("large"), 99, 10);
        assert_eq!(f.made_again.len(), 1, "never the newest");
    }

    #[test]
    fn open_files_read_write_and_append() {
        let mut f = File::create("/f/x").unwrap();
        f.write_all(b"hello").unwrap();
        f.seek(SeekFrom::Start(1)).unwrap();
        f.write_all(b"a").unwrap();
        let mut rest = String::new();
        f.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "llo");
        OpenOptions::new().append(true).open("/f/x").unwrap().write_all(b"!").unwrap();
        assert_eq!(read("/f/x").unwrap(), b"hallo!");
        assert!(File::create_new("/f/x").is_err() && File::open("/f/y").is_err());
    }

    #[test]
    fn a_save_that_is_not_handed_over_fails() {
        // As the plan is saved: under another name first.
        let save = |to: &str| {
            let part = format!("{to}.7.new");
            write(&part, "new")?;
            rename(&part, to)
        };
        let to = "/picked/1/a.mission";
        give(to, b"old".to_vec());
        assert!(save(to).is_err(), "nothing would offer it");

        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        hand_over_with(move |p, bytes| {
            lock(&g).push((p.to_path_buf(), bytes.to_vec()));
            if p.ends_with("blocked") {
                Err(ErrorKind::PermissionDenied.into())
            } else {
                Ok(())
            }
        });
        // One opened, one from the last visit that this one never had, a new one.
        for to in [to, "/picked/9/b.mission", "/saved/2/c.mission"] {
            save(to).unwrap();
            assert_eq!(std::mem::take(&mut *lock(&got)), [(to.into(), b"new".to_vec())], "once, whole");
        }
        assert!(save("/saved/3/blocked").is_err(), "the browser refused");
    }
}
