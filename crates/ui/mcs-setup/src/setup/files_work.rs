//! VEHICLE > MAVFTP: what runs on a thread (src/vehicle/ftpStore.ts, src-tauri/src/ftp.rs). One
//! conversation per file, so others get their turn between two files of a batch.

use mcs_ui::tr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use egui::Context;
use mcs_vehicle::ftp::{Ftp, FtpEntry, FtpEntryKind, join};
use mcs_vehicle::hub::Hub;

use super::files_save::{folders_inside, inside, local_name_problem, save_new, save_replacing};

/// Largest file shown as text.
pub const VIEW_MAX: u32 = 256 * 1024;

/// Whose files: a vehicle's autopilot now, any component of it once one can be picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Target {
    pub sysid: u8,
    pub compid: u8,
}

/// A folder of a component, on one link: what an action works on, taken once when it starts (a
/// command for another link fails: "the link changed").
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Place {
    pub target: Target,
    pub path: String,
    pub link: u64,
}

impl Place {
    pub fn file(&self, name: &str) -> String {
        join(&self.path, name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Download,
    Upload,
}

/// The transfer running, as the status line shows it.
#[derive(Debug, Clone)]
pub struct Transfer {
    /// The file on the vehicle (or the folder being listed for a folder download).
    pub path: String,
    pub direction: Direction,
    pub done: u64,
    /// 0: the vehicle didn't say how big the file is.
    pub total: u64,
    pub started: Instant,
    /// This file's number (from 1) and how many there are; (0, 0) while listing folders.
    pub batch: Option<(usize, usize)>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Batch {
    pub files: usize,
    pub bytes: u64,
    /// Left alone: a file of that name was already on this PC.
    pub skipped: usize,
    /// "name: why" for each that failed.
    pub failed: Vec<String>,
}

/// An error that ends a whole batch, not just its file.
fn ends(e: &str) -> bool {
    e == "cancelled" || e.ends_with("the link changed")
}

/// A job's side of the page: where it works, its cancel flag (its own: a cancel never carries
/// over) and what it shows.
#[derive(Clone)]
pub struct Work {
    pub hub: Arc<Hub>,
    pub place: Place,
    pub cancel: Arc<AtomicBool>,
    pub shown: Arc<Mutex<Option<Transfer>>>,
    pub ctx: Context,
}

impl Work {
    fn show(&self, t: Option<Transfer>) {
        *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = t;
        self.ctx.request_repaint();
    }

    fn cancelled(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::SeqCst) {
            Err("cancelled".into())
        } else {
            Ok(())
        }
    }

    /// An FTP conversation with the place's component, only on the link it was seen on.
    pub fn ftp<T>(&self, f: impl FnOnce(&mut Ftp) -> Result<T, String>) -> Result<T, String> {
        let Place { target, link, .. } = self.place;
        if self.hub.link_id() != link {
            return Err("the link changed".into());
        }
        let (compid, _) = self.hub.component_target(target.sysid, Some(target.compid))?;
        let mut ftp = Ftp::new_on(&self.hub, link, target.sysid, compid).cancel_on(&self.cancel);
        // Cancelled while another conversation had its turn.
        ftp.cancelled()?;
        f(&mut ftp)
    }

    /// One file's transfer, shown while it runs.
    fn transfer<T>(
        &self,
        path: &str,
        direction: Direction,
        batch: Option<(usize, usize)>,
        run: impl FnOnce(&mut Ftp, &dyn Fn(u64, u64)) -> Result<T, String>,
    ) -> Result<T, String> {
        self.show(Some(Transfer {
            path: path.into(),
            direction,
            done: 0,
            total: 0,
            started: Instant::now(),
            batch,
        }));
        let progress = |done, total| {
            if let Some(t) = self.shown.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
                (t.done, t.total) = (done, total);
            }
            self.ctx.request_repaint_after(Duration::from_millis(100));
        };
        let r = self.ftp(|ftp| run(ftp, &progress));
        self.show(None);
        r
    }

    pub fn list(&self, path: &str) -> Result<Vec<FtpEntry>, String> {
        self.ftp(|ftp| ftp.list(path))
    }

    /// File `name` to `dest`, replacing a file there (only once the new copy is whole); its size.
    pub fn download(&self, name: &str, dest: &Path) -> Result<u64, String> {
        let path = self.place.file(name);
        self.transfer(&path, Direction::Download, None, |ftp, progress| {
            let data = ftp.read(&path, progress)?;
            save_replacing(dest, &data)?;
            Ok(data.len() as u64)
        })
    }

    pub fn view(&self, name: &str) -> Result<String, String> {
        let path = self.place.file(name);
        self.transfer(&path, Direction::Download, None, |ftp, progress| {
            match ftp.read_at_most(&path, VIEW_MAX, progress)? {
                Some(data) => Ok(String::from_utf8_lossy(&data).into_owned()),
                None => Err(tr!(
                    "{path} is too big to view (over {size} KiB): download it instead",
                    path,
                    size = VIEW_MAX / 1024
                )),
            }
        })
    }

    /// Every file under `entries` of folder `dir`, with where each goes under `local`; names this
    /// PC can't have go to `failed`.
    fn walk(&self, dir: &str, local: &Path, entries: &[FtpEntry], out: &mut Vec<(String, PathBuf)>, failed: &mut Vec<String>) -> Result<(), String> {
        for e in entries {
            self.cancelled()?;
            let remote = join(dir, &e.name);
            if let Some(why) = local_name_problem(&e.name) {
                failed.push(format!("{remote}: {why}"));
            } else if e.kind == FtpEntryKind::File {
                out.push((remote, local.join(&e.name)));
            } else {
                let inner = self.transfer(&remote, Direction::Download, Some((0, 0)), |ftp, _| ftp.list(&remote))?;
                self.walk(&remote, &local.join(&e.name), &inner, out, failed)?;
            }
        }
        Ok(())
    }

    /// Files and whole folders into `root`, keeping the folders. A file already there is kept;
    /// nothing is written outside `root`.
    pub fn download_many(&self, entries: &[FtpEntry], root: &Path) -> Result<Batch, String> {
        let mut r = Batch::default();
        let mut files = Vec::new();
        self.walk(&self.place.path, root, entries, &mut files, &mut r.failed)?;
        for (i, (remote, dest)) in files.iter().enumerate() {
            self.cancelled()?;
            match self.download_inside(remote, dest, root, (i + 1, files.len())) {
                Ok(Some(n)) => (r.files, r.bytes) = (r.files + 1, r.bytes + n),
                Ok(None) => r.skipped += 1,
                Err(e) if ends(&e) => return Err(e),
                Err(e) => r.failed.push(format!("{}: {e}", base_name(remote))),
            }
        }
        Ok(r)
    }

    fn download_inside(&self, remote: &str, dest: &Path, root: &Path, batch: (usize, usize)) -> Result<Option<u64>, String> {
        inside(root, dest)?;
        if dest.exists() {
            return Ok(None);
        }
        self.transfer(remote, Direction::Download, Some(batch), |ftp, progress| {
            let data = ftp.read(remote, progress)?;
            if let Some(dir) = dest.parent() {
                folders_inside(root, dir)?;
            }
            Ok(save_new(dest, &data)?.then_some(data.len() as u64))
        })
    }

    /// Files from this PC into the folder (replacing ones of the same name), each checked by the
    /// vehicle's CRC32.
    pub fn upload_many(&self, sources: &[PathBuf]) -> Result<Batch, String> {
        let mut r = Batch::default();
        for (i, source) in sources.iter().enumerate() {
            self.cancelled()?;
            let name = file_name(source);
            let path = self.place.file(&name);
            let batch = (sources.len() > 1).then_some((i + 1, sources.len()));
            let sent = std::fs::read(source).map_err(|e| format!("{}: {e}", source.display())).and_then(|data| {
                self.transfer(&path, Direction::Upload, batch, |ftp, progress| ftp.write(&path, &data, progress))?;
                Ok(data.len() as u64)
            });
            match sent {
                Ok(n) => (r.files, r.bytes) = (r.files + 1, r.bytes + n),
                Err(e) if ends(&e) => return Err(e),
                Err(e) => r.failed.push(format!("{name}: {e}")),
            }
        }
        Ok(r)
    }

    /// Delete files and empty folders; "name: why" for each that stayed.
    pub fn remove_many(&self, entries: &[FtpEntry]) -> Result<Vec<String>, String> {
        let mut failed = Vec::new();
        for e in entries {
            let path = self.place.file(&e.name);
            let dir = e.kind == FtpEntryKind::Dir;
            match self.ftp(|ftp| if dir { ftp.remove_dir(&path) } else { ftp.remove_file(&path) }) {
                Ok(()) => {}
                Err(why) if ends(&why) => return Err(why),
                Err(why) if dir && why.ends_with("failed") => failed.push(tr!("{name}: not empty", name = e.name)),
                Err(why) => failed.push(format!("{}: {why}", e.name)),
            }
        }
        Ok(failed)
    }
}

/// The last part of a path on the vehicle.
pub fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The name of a file on this PC.
pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::super::files_fake::{Rig, bytes};
    use super::*;
    use mcs_vehicle::ftp_fake::FakeFtp;

    fn work(rig: &Rig, path: &str) -> Work {
        Work {
            hub: rig.hub.clone(),
            place: Place {
                target: rig.target(),
                path: path.into(),
                link: rig.hub.link_id(),
            },
            cancel: Arc::default(),
            shown: Arc::default(),
            ctx: Context::default(),
        }
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mcs-native-ftp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn folders_come_whole_and_nothing_is_replaced_or_escapes() {
        let mut fs = FakeFtp::default();
        fs.put("/APM/LOGS/1.BIN", bytes(3000));
        fs.put("/APM/LOGS/2.BIN", bytes(500));
        fs.put("/APM/LOGS/..\\..\\evil.txt", b"x".to_vec());
        fs.put("/APM/LOGS/CON", b"x".to_vec());
        fs.put("/APM/a.txt", b"vehicle's".to_vec());
        let rig = Rig::start(fs);
        let dir = folder("many");
        std::fs::write(dir.join("a.txt"), b"mine").unwrap();
        let w = work(&rig, "/APM");
        let entries = w.list("/APM").unwrap();
        let r = w.download_many(&entries, &dir).unwrap();
        assert_eq!((r.files, r.bytes, r.skipped, r.failed.len()), (2, 3500, 1, 2), "{r:?}");
        assert_eq!(std::fs::read(dir.join("LOGS").join("1.BIN")).unwrap(), bytes(3000));
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"mine");
        assert_eq!(std::fs::read_dir(dir.join("LOGS")).unwrap().count(), 2);
        assert!(w.shown.lock().unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn uploads_deletes_views() {
        let mut fs = FakeFtp::default();
        fs.put("/d/x.txt", b"hello \xff".to_vec());
        fs.put("/d/full/y", b"y".to_vec());
        fs.put("/d/big.bin", vec![0; VIEW_MAX as usize + 1]);
        let rig = Rig::start(fs);
        let dir = folder("up");
        std::fs::write(dir.join("x.txt"), bytes(4000)).unwrap();
        let w = work(&rig, "/d");
        assert_eq!(w.view("x.txt").unwrap(), "hello \u{fffd}");
        assert!(w.view("big.bin").unwrap_err().contains("too big to view"));
        let r = w.upload_many(&[dir.join("x.txt"), dir.join("missing")]).unwrap();
        assert_eq!((r.files, r.bytes, r.failed.len()), (1, 4000, 1));
        assert_eq!(rig.fs.lock().unwrap().file("/d/x.txt"), Some(&bytes(4000)));
        assert_eq!(w.download("x.txt", &dir.join("back")).unwrap(), 4000);
        let entries = w.list("/d").unwrap();
        let some: Vec<_> = entries.into_iter().filter(|e| e.name != "big.bin").collect();
        assert_eq!(w.remove_many(&some).unwrap(), ["full: not empty"]);
        assert!(rig.fs.lock().unwrap().file("/d/x.txt").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_and_another_link_end_the_batch() {
        let mut fs = FakeFtp::default();
        fs.put("/1", bytes(10));
        let rig = Rig::start(fs);
        let dir = folder("cancel");
        let w = work(&rig, "/");
        let entries = w.list("/").unwrap();
        w.cancel.store(true, Ordering::SeqCst);
        assert_eq!(w.download_many(&entries, &dir).unwrap_err(), "cancelled");
        assert_eq!(w.upload_many(&[dir.join("x")]).unwrap_err(), "cancelled");
        let mut w = work(&rig, "/");
        w.place.link += 1;
        assert_eq!(w.remove_many(&entries).unwrap_err(), "the link changed");
        assert!(rig.fs.lock().unwrap().file("/1").is_some());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
