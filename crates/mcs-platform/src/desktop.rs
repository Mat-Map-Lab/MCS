//! [`super`] on the desktop: threads, and the system's dialogs.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::{Edition, FileDialog, Next};

pub const fn edition() -> Edition {
    Edition::Desktop
}

/// Do `work` beside the UI. An error: it won't be done.
pub fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
    std::thread::Builder::new().name(name.into()).spawn(work).map(drop)
}

/// [`spawn`] for `async` work. It is made and stays on its thread, where its waits block.
pub fn go<F: Future<Output = ()> + 'static>(name: &str, work: impl FnOnce() -> F + Send + 'static) -> io::Result<()> {
    spawn(name, move || {
        let mut work = std::pin::pin!(work());
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        while work.as_mut().poll(&mut cx).is_pending() {
            std::thread::sleep(Duration::from_millis(1));
        }
    })
}

/// A shorter pause is slept, exactly, and a wake waits for its end.
const EXACT: Duration = Duration::from_millis(20);

#[derive(Default)]
struct Signal {
    /// Woken, and to stop.
    state: Mutex<(bool, bool)>,
    changed: Condvar,
}

/// Work beside the UI that goes on until this is dropped.
pub struct Worker(Arc<Signal>);

impl Worker {
    /// The first step at once.
    pub fn start(name: &str, mut step: impl FnMut() -> Next + Send + 'static) -> Self {
        let signal = Arc::new(Signal::default());
        let s = signal.clone();
        let run = move || {
            loop {
                let next = step();
                let mut state = s.state.lock().unwrap_or_else(PoisonError::into_inner);
                loop {
                    if state.1 || next == Next::Stop {
                        return;
                    }
                    if std::mem::take(&mut state.0) || next == Next::Again {
                        break;
                    }
                    state = match next {
                        Next::At(t) => {
                            let left = t.saturating_duration_since(Instant::now());
                            if left.is_zero() {
                                break;
                            }
                            // Windows wakes a wait only every ~15 ms: too late for the telemetry.
                            if left < EXACT {
                                drop(state);
                                std::thread::sleep(left);
                                state = s.state.lock().unwrap_or_else(PoisonError::into_inner);
                                continue;
                            }
                            s.changed.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0
                        }
                        _ => s.changed.wait(state).unwrap_or_else(PoisonError::into_inner),
                    };
                }
            }
        };
        if let Err(e) = spawn(name, run) {
            log::error!("{name} could not start: {e}");
        }
        Self(signal)
    }

    /// A step now, or once more after the one being done.
    pub fn wake(&self) {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner).0 = true;
        self.0.changed.notify_one();
    }
}

impl Worker {
    /// Goes on until it answers [`Next::Stop`].
    pub fn detach(self) {
        std::mem::forget(self);
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner).1 = true;
        self.0.changed.notify_one();
    }
}

fn native(d: FileDialog) -> rfd::FileDialog {
    let mut n = rfd::FileDialog::new();
    if let Some(t) = d.title {
        n = n.set_title(t);
    }
    for (name, extensions) in d.filters {
        n = n.add_filter(name, &extensions);
    }
    if let Some(dir) = d.directory {
        n = n.set_directory(dir);
    }
    if d.file_name.is_empty() { n } else { n.set_file_name(d.file_name) }
}

pub fn open(d: FileDialog, name: &str, then: impl FnOnce(Option<PathBuf>) + Send + 'static) -> io::Result<()> {
    spawn(name, move || then(d.pick_file()))
}

pub fn save(d: FileDialog, name: &str, then: impl FnOnce(Option<PathBuf>) + Send + 'static) -> io::Result<()> {
    spawn(name, move || then(d.save_file()))
}

/// Dialogs that wait for the answer: for pages a browser doesn't have; not on the UI thread.
impl FileDialog {
    pub fn pick_file(self) -> Option<PathBuf> {
        native(self).pick_file()
    }
    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        native(self).pick_files()
    }
    pub fn save_file(self) -> Option<PathBuf> {
        native(self).save_file()
    }
    pub fn pick_folder(self) -> Option<PathBuf> {
        native(self).pick_folder()
    }
}

/// A question with Yes and No in a window of the system's; waits for the answer.
pub fn confirm(title: &str, question: String) -> bool {
    let d = rfd::MessageDialog::new().set_title(title).set_level(rfd::MessageLevel::Warning);
    d.set_description(question).set_buttons(rfd::MessageButtons::YesNo).show() == rfd::MessageDialogResult::Yes
}

/// Phones and tablets run the browser's.
pub fn touch() -> bool {
    false
}

/// It can be used with a finger, beside a mouse or without one. Known on Windows only.
pub fn touch_screen() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_MAXIMUMTOUCHES};
        // SAFETY: it only takes the number of a setting.
        unsafe { GetSystemMetrics(SM_MAXIMUMTOUCHES) > 0 }
    }
    #[cfg(not(windows))]
    false
}

/// The languages of the system's own windows, the preferred one first ("de-DE").
#[cfg(windows)]
pub fn languages() -> Vec<String> {
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    use windows::core::PWSTR;

    let (mut count, mut size) = (0, 0);
    // SAFETY: without a buffer it only says how long the list is.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &raw mut count, None, &raw mut size) }.is_err() {
        return Vec::new();
    }
    let mut names = vec![0_u16; size as usize];
    // SAFETY: `names` has the `size` characters it asked for.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &raw mut count, Some(PWSTR(names.as_mut_ptr())), &raw mut size) }.is_err() {
        return Vec::new();
    }
    names.split(|c| *c == 0).filter(|n| !n.is_empty()).map(String::from_utf16_lossy).collect()
}

/// The languages of the system's own windows, the preferred one first ("de_DE.UTF-8").
#[cfg(not(windows))]
pub fn languages() -> Vec<String> {
    let set = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
    let first = set("LANGUAGE").or_else(|| set("LC_ALL")).or_else(|| set("LC_MESSAGES")).or_else(|| set("LANG"));
    first.iter().flat_map(|v| v.split(':')).map(|l| l.replace('_', "-")).collect()
}
