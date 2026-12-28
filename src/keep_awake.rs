//! Keeps Windows from sleeping, turning the screen off and locking for inactivity while a vehicle
//! is connected (src-tauri/src/keep_awake.rs). A power request ("display required" and "system
//! required", which `powercfg /requests` lists) is held only then. A lock time set by policy still
//! applies: no program can override it.

use std::sync::Arc;
use std::time::Duration;

use mcs_vehicle::hub::{Hub, Snapshot};

use crate::settings::Key;

pub const KEEP_AWAKE: Key<bool> = Key::new("system.keepAwake", || true);

/// Whether MCS can hold off sleep on this system.
pub const WORKS: bool = cfg!(windows);

/// The vehicles heard from now.
pub fn connected(s: &Snapshot) -> usize {
    s.vehicles.iter().filter(|v| v.connected).count()
}

/// Look once a second, on a thread of its own: a minimized window draws no frames. Ends with the
/// hub, and with it the request.
pub fn start(hub: &Arc<Hub>) {
    if !WORKS {
        return;
    }
    let hub = Arc::downgrade(hub);
    let spawned = std::thread::Builder::new().name("keep-awake".into()).spawn(move || {
        let mut held = None;
        while let Some(h) = hub.upgrade() {
            let want = KEEP_AWAKE.get() && connected(&h.snapshot()) > 0;
            drop(h);
            follow(&mut held, want, power::hold);
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    if let Err(e) = spawned {
        log::error!("Windows is not kept awake: {e}");
    }
}

/// `held`: None while not wanted. One that Windows refused is not asked for again until the next
/// vehicle connects.
fn follow<T>(held: &mut Option<Option<T>>, want: bool, hold: impl FnOnce() -> Result<T, String>) {
    if want == held.is_some() {
        return;
    }
    *held = want.then(|| match hold() {
        Ok(r) => {
            log::info!("keeping Windows awake: a vehicle is connected");
            Some(r)
        }
        Err(e) => {
            log::warn!("couldn't hold off Windows' sleep and lock: {e}");
            None
        }
    });
    if !want {
        log::info!("Windows may sleep and lock again");
    }
}

#[cfg(windows)]
mod power {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Power::{PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired, PowerSetRequest};
    use windows::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
    use windows::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};
    use windows::core::PWSTR;

    /// Windows drops the request when its handle is closed.
    pub struct Request(HANDLE);

    impl Drop for Request {
        fn drop(&mut self) {
            // SAFETY: the handle made in `hold`, closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    pub fn hold() -> Result<Request, String> {
        // Windows copies the text.
        let mut reason: Vec<u16> = "MCS: a vehicle is connected".encode_utf16().chain([0]).collect();
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: PWSTR(reason.as_mut_ptr()),
            },
        };
        // SAFETY: `context` and its string live for the call; the handle is owned by `Request`.
        unsafe {
            let r = Request(PowerCreateRequest(&context).map_err(|e| e.to_string())?);
            for kind in [PowerRequestDisplayRequired, PowerRequestSystemRequired] {
                PowerSetRequest(r.0, kind).map_err(|e| e.to_string())?;
            }
            Ok(r)
        }
    }
}

#[cfg(not(windows))]
mod power {
    pub fn hold() -> Result<(), String> {
        Err("only on Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn held_only_while_wanted() {
        let request = Rc::new(());
        let mut held = None;
        let hold = || Ok(request.clone());
        follow(&mut held, false, hold);
        assert_eq!(Rc::strong_count(&request), 1);
        follow(&mut held, true, hold);
        follow(&mut held, true, || panic!("asked for twice"));
        assert_eq!(Rc::strong_count(&request), 2);
        follow(&mut held, false, hold);
        assert_eq!(Rc::strong_count(&request), 1);
        // Refused: not asked for every second.
        follow(&mut held, true, || Err("no".into()));
        follow(&mut held, true, || panic!("asked for again"));
    }
}
