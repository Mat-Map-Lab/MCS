//! What a program does with the PC it runs on, the same on the desktop and in a browser: work beside
//! the UI, file dialogs, downloads. A page has no threads and may never wait, so everything answers
//! later. The clock and files are plain `std` on both (`mcs-web-std` stands in for it in a page:
//! what is written in MCS's folder is kept by the browser).
//!
//! - One piece of work: [`spawn`]. In a page it runs whole at a later turn of the event loop, so it
//!   must neither loop nor wait for something else in the page.
//! - One that waits for the vehicle: [`go`], with `async` code.
//! - Work that goes on: a [`Worker`], made of short steps.
//! - Files the user picks: [`FileDialog::open`] and [`FileDialog::save`], then the work with the
//!   answer ([`Ask::then`]).
//! - What a page can't do at all (serial ports, plugins, windows of their own…): hidden unless
//!   [`DESKTOP`].

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod settings;

use std::path::{Path, PathBuf};
use std::time::Instant;

#[cfg_attr(target_arch = "wasm32", path = "browser.rs")]
#[cfg_attr(not(target_arch = "wasm32"), path = "desktop.rs")]
mod imp;

#[cfg(target_arch = "wasm32")]
pub use imp::offer_saved;
pub use imp::{Worker, confirm, edition, go, spawn, touch};

pub const DESKTOP: bool = cfg!(not(target_arch = "wasm32"));

/// No sounds and no speech (`MCS_QUIET`): trial runs on a PC somebody works at.
pub fn quiet() -> bool {
    std::env::var_os("MCS_QUIET").is_some()
}

/// A user's file as messages name it: a page doesn't know its folder.
pub fn shown(path: &Path) -> String {
    match path.file_name() {
        Some(name) if !DESKTOP => name.to_string_lossy().into_owned(),
        _ => path.display().to_string(),
    }
}

/// Which MCS this is: the program, or one of the three web pages (`data-mcs` in packaging/web/).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    Desktop,
    /// Plans only: it has no vehicle, ever.
    Planner,
    /// With a pretend vehicle in the page.
    Demo,
    /// Served by an MCS on a PC, whose vehicle it shares as one more ground station.
    Remote,
}

/// Whether work can block until the vehicle answers, as parameters, files and setup commands do.
/// Not in a page whose vehicle is behind the network: nothing arrives while a page waits. What needs
/// it isn't shown there; missions await their answers instead ([`go`]). The demo's plane is in the
/// page, and answers at once.
pub fn can_wait() -> bool {
    edition() != Edition::Remote
}

/// What a [`Worker`] does after a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// There is more to do now.
    Again,
    /// Nothing until [`Worker::wake`].
    Idle,
    /// The next step then, or when woken.
    At(Instant),
    /// It is over.
    Stop,
}

/// A file dialog, built as rfd's. In a page a picked file is read into memory first, and one to save
/// is downloaded each time it is written.
#[derive(Debug, Clone, Default)]
#[must_use]
pub struct FileDialog {
    title: Option<String>,
    /// Their names, and extensions without the dot; "*": every file.
    filters: Vec<(String, Vec<String>)>,
    directory: Option<PathBuf>,
    file_name: String,
}

impl FileDialog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn add_filter(mut self, name: impl Into<String>, extensions: &[impl ToString]) -> Self {
        self.filters.push((name.into(), extensions.iter().map(ToString::to_string).collect()));
        self
    }

    pub fn set_directory(mut self, dir: impl AsRef<Path>) -> Self {
        self.directory = Some(dir.as_ref().into());
        self
    }

    pub fn set_file_name(mut self, name: impl Into<String>) -> Self {
        self.file_name = name.into();
        self
    }

    /// To open a file.
    pub fn open(self) -> Ask {
        Ask::Open(self)
    }

    /// Where to save one.
    pub fn save(self) -> Ask {
        Ask::Save(self)
    }
}

/// What is asked before a piece of work.
pub enum Ask {
    Nothing,
    Open(FileDialog),
    Save(FileDialog),
}

impl Ask {
    /// Ask, then do `work` with the answer (None: canceled, or nothing was asked), as [`spawn`].
    pub fn then(self, name: &str, work: impl FnOnce(Option<PathBuf>) + Send + 'static) -> std::io::Result<()> {
        match self {
            Self::Nothing => spawn(name, move || work(None)),
            Self::Open(d) => imp::open(d, name, work),
            Self::Save(d) => imp::save(d, name, work),
        }
    }
}

/// The file's folder in Explorer, with the file selected. Waits for Explorer: not on the UI thread.
#[cfg(windows)]
pub fn reveal(file: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // Explorer opens some other folder when it can't find the file.
    std::fs::metadata(file)?;
    let file = std::path::absolute(file)?;
    // Its own quoting: "/select," stays outside. Its exit code says nothing.
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", file.display()))
        .status()
        .map(drop)
}

/// The file's folder.
#[cfg(not(windows))]
pub fn reveal(file: &std::path::Path) -> std::io::Result<()> {
    let folder = file.parent().unwrap_or(std::path::Path::new("."));
    std::process::Command::new("xdg-open").arg(folder).status().map(drop)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    use super::*;

    fn soon<T>(rx: &Receiver<T>) -> T {
        rx.recv_timeout(Duration::from_secs(20)).expect("in time")
    }

    #[test]
    fn a_worker_steps_when_due_or_woken_and_ends_when_dropped() {
        let (tx, steps) = channel();
        let mut n = 0;
        let worker = Worker::start("test", move || {
            n += 1;
            let _ = tx.send(n);
            match n {
                1 => Next::Again,
                2 => Next::At(Instant::now() + Duration::from_millis(5)),
                _ => Next::Idle,
            }
        });
        assert_eq!([soon(&steps), soon(&steps), soon(&steps)], [1, 2, 3]);
        assert!(steps.recv_timeout(Duration::from_millis(50)).is_err(), "idle");
        worker.wake();
        assert_eq!(soon(&steps), 4);
        drop(worker);
        let end = steps.recv_timeout(Duration::from_secs(20));
        assert_eq!(end, Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
    }

    #[test]
    fn a_wake_during_a_step_is_not_lost() {
        let (tx, steps) = channel();
        let (go, wait) = channel::<()>();
        let worker = Worker::start("test", move || {
            let _ = tx.send(());
            let _ = wait.recv();
            Next::Idle
        });
        soon(&steps);
        worker.wake();
        go.send(()).unwrap();
        soon(&steps);
        go.send(()).unwrap();
    }
}
