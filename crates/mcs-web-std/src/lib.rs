//! std for MCS in a browser. std itself compiles for wasm32-unknown-unknown, but a page has no
//! threads and must never wait, and std *panics* there on the clock, on a sleep and on a wait.
//! Here:
//!
//! - the clock works (`web-time`);
//! - a thread is refused, as std does (`Builder::spawn` is an error): work goes through the app's
//!   `platform` instead;
//! - a wait with a time limit is over at once, as if the time had passed ([`idle`]);
//! - files are kept in memory, those in [`fs::KEPT`] in the browser's storage too;
//! - sockets and programs give std's own "not supported" errors.
//!
//! A crate takes it with `extern crate mcs_web_std as std;` in its root, for wasm32 only. For every
//! other target this crate is std and nothing else.

pub use std::*;

// Its tests, on a PC, use only some of it.
#[cfg(any(test, target_arch = "wasm32"))]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod files;

#[cfg(target_arch = "wasm32")]
pub use browser::{env, fs, idle, process, sync, thread, time};

#[cfg(target_arch = "wasm32")]
mod instant;
#[cfg(target_arch = "wasm32")]
mod browser {
    pub mod time {
        pub use crate::instant::Instant;
        pub use std::time::{Duration, TryFromFloatSecsError};
        pub use web_time::{SystemTime, SystemTimeError, UNIX_EPOCH};
    }

    pub mod thread {
        use std::any::Any;
        use std::io;
        use std::marker::PhantomData;
        pub use std::thread::*;
        use std::time::Duration;

        pub fn sleep(_: Duration) {
            super::idle::step();
        }
        pub fn yield_now() {}

        /// Of a thread that never ran.
        pub struct JoinHandle<T>(PhantomData<fn() -> T>);

        impl<T> JoinHandle<T> {
            pub fn join(self) -> Result<T> {
                Err(Box::new("no threads in the browser") as Box<dyn Any + Send>)
            }
            pub fn is_finished(&self) -> bool {
                true
            }
            pub fn thread(&self) -> Thread {
                current()
            }
        }

        pub fn spawn<F: FnOnce() -> T + Send + 'static, T: Send + 'static>(_: F) -> JoinHandle<T> {
            JoinHandle(PhantomData)
        }

        #[derive(Default)]
        pub struct Builder;

        impl Builder {
            pub fn new() -> Self {
                Self
            }
            pub fn name(self, _: String) -> Self {
                self
            }
            pub fn stack_size(self, _: usize) -> Self {
                self
            }
            pub fn spawn<F: FnOnce() -> T + Send + 'static, T: Send + 'static>(self, _: F) -> io::Result<JoinHandle<T>> {
                Err(io::Error::new(io::ErrorKind::Unsupported, "no threads in the browser"))
            }
        }
    }

    pub mod process {
        pub use std::process::*;
        pub fn id() -> u32 {
            0
        }
    }

    pub mod env {
        pub use std::env::*;
        use std::ffi::OsString;

        /// MCS's own folder is in LOCALAPPDATA; a page has no other variables.
        pub fn var_os(name: impl AsRef<std::ffi::OsStr>) -> Option<OsString> {
            (name.as_ref() == "LOCALAPPDATA").then(|| "/".into())
        }
        pub fn var(name: impl AsRef<std::ffi::OsStr>) -> Result<String, VarError> {
            var_os(name).and_then(|v| v.into_string().ok()).ok_or(VarError::NotPresent)
        }
        pub fn temp_dir() -> std::path::PathBuf {
            "/tmp".into()
        }

        /// The program, then what follows `?` in the address, `&` between two. Only for trying MCS
        /// out, on a page of this PC: a link to the public one must not make MCS do things.
        pub fn args() -> impl Iterator<Item = String> {
            let place = web_sys::window().map(|w| w.location());
            let asked = place
                .filter(|l| l.hostname().is_ok_and(|h| h == "127.0.0.1"))
                .and_then(|l| l.search().ok())
                .unwrap_or_default();
            let given: Vec<String> = asked
                .trim_start_matches('?')
                .split('&')
                .filter(|a| !a.is_empty())
                .filter_map(|a| js_sys::decode_uri_component(a).ok().map(String::from))
                .collect();
            std::iter::once("mcs".to_string()).chain(given)
        }
    }

    pub mod fs {
        pub use crate::files::*;
    }

    /// What goes on while something waits: a pretend vehicle in this page can answer meanwhile.
    pub mod idle {
        use std::cell::RefCell;

        type Step = Box<dyn FnMut() -> bool>;
        thread_local!(static STEP: RefCell<Option<Step>> = const { RefCell::new(None) });

        /// `step` does some of it, and says whether there may be more.
        pub fn set(step: impl FnMut() -> bool + 'static) {
            STEP.with_borrow_mut(|s| *s = Some(Box::new(step)));
        }

        /// One step. False: there is nothing to wait for.
        pub(crate) fn step() -> bool {
            // Taken out: it may wait itself.
            let Some(mut f) = STEP.with_borrow_mut(Option::take) else { return false };
            let more = f();
            STEP.with_borrow_mut(|s| *s = Some(f));
            more
        }
    }

    pub mod sync {
        pub use std::sync::*;
        use std::time::Duration;

        pub struct WaitTimeoutResult(());
        impl WaitTimeoutResult {
            pub fn timed_out(&self) -> bool {
                true
            }
        }

        /// Waiting ends at once.
        #[derive(Debug, Default)]
        pub struct Condvar(());
        impl Condvar {
            pub const fn new() -> Self {
                Self(())
            }
            pub fn notify_one(&self) {}
            pub fn notify_all(&self) {}
            pub fn wait_timeout<'a, T>(&self, g: MutexGuard<'a, T>, _: Duration) -> LockResult<(MutexGuard<'a, T>, WaitTimeoutResult)> {
                Ok((g, WaitTimeoutResult(())))
            }
            /// Never ends in a page: only a thread may ask for it, and there are none.
            #[allow(clippy::panic)] // going on would hang the page: nothing can wake it
            pub fn wait<'a, T>(&self, _: MutexGuard<'a, T>) -> LockResult<MutexGuard<'a, T>> {
                panic!("a wait without an end in the browser")
            }
            pub fn wait_while<'a, T, F: FnMut(&mut T) -> bool>(&self, g: MutexGuard<'a, T>, _: F) -> LockResult<MutexGuard<'a, T>> {
                self.wait(g)
            }
            pub fn wait_timeout_while<'a, T, F: FnMut(&mut T) -> bool>(
                &self,
                g: MutexGuard<'a, T>,
                _: Duration,
                _: F,
            ) -> LockResult<(MutexGuard<'a, T>, WaitTimeoutResult)> {
                Ok((g, WaitTimeoutResult(())))
            }
        }

        pub mod mpsc {
            use std::sync::mpsc as real;
            pub use std::sync::mpsc::*;
            use std::time::Duration;

            #[derive(Debug)]
            pub struct Receiver<T>(real::Receiver<T>);

            impl<T> Receiver<T> {
                pub fn try_recv(&self) -> Result<T, TryRecvError> {
                    self.0.try_recv()
                }
                pub fn recv_timeout(&self, _: Duration) -> Result<T, RecvTimeoutError> {
                    loop {
                        match self.0.try_recv() {
                            Ok(v) => return Ok(v),
                            Err(TryRecvError::Disconnected) => return Err(RecvTimeoutError::Disconnected),
                            Err(TryRecvError::Empty) if !super::super::idle::step() => return Err(RecvTimeoutError::Timeout),
                            Err(TryRecvError::Empty) => {}
                        }
                    }
                }
                /// Nothing there now: as if the other end were gone.
                pub fn recv(&self) -> Result<T, RecvError> {
                    self.0.try_recv().map_err(|_| RecvError)
                }
                pub fn try_iter(&self) -> impl Iterator<Item = T> + '_ {
                    self.0.try_iter()
                }
                pub fn iter(&self) -> impl Iterator<Item = T> + '_ {
                    self.0.try_iter()
                }
            }

            impl<'a, T> IntoIterator for &'a Receiver<T> {
                type Item = T;
                type IntoIter = TryIter<'a, T>;
                fn into_iter(self) -> TryIter<'a, T> {
                    self.0.try_iter()
                }
            }

            impl<T> IntoIterator for Receiver<T> {
                type Item = T;
                type IntoIter = std::vec::IntoIter<T>;
                fn into_iter(self) -> Self::IntoIter {
                    self.0.try_iter().collect::<Vec<_>>().into_iter()
                }
            }

            pub fn channel<T>() -> (Sender<T>, Receiver<T>) {
                let (tx, rx) = real::channel();
                (tx, Receiver(rx))
            }

            pub fn sync_channel<T>(bound: usize) -> (SyncSender<T>, Receiver<T>) {
                let (tx, rx) = real::sync_channel(bound);
                (tx, Receiver(rx))
            }
        }
    }
}
