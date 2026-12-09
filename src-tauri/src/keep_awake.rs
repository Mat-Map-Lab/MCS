//! Keeps Windows from sleeping, turning the screen off and locking for inactivity while a vehicle
//! (a real one or a simulator) is connected, unless the user unticks it (SYSTEM > Settings; on by
//! default). A Windows power request ("display
//! required" + "system required", with MCS's reason) is held only while both are true; `powercfg
//! /requests` lists it. A policy that locks the PC after a set time (Group Policy "machine
//! inactivity limit") still applies: no program can override it.
//!
//! `update` is called by the telemetry pump on every frame; it only touches Windows when the
//! answer changes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Held while the user wants it and a vehicle is connected.
pub fn wanted(enabled: bool, vehicle_connected: bool) -> bool {
    enabled && vehicle_connected
}

pub struct KeepAwake {
    enabled: AtomicBool,
    /// Whether the request is held now (the fast path compares against this).
    held: AtomicBool,
    request: Mutex<Request>,
}

impl Default for KeepAwake {
    fn default() -> Self {
        Self::new()
    }
}

impl KeepAwake {
    pub fn new() -> Self {
        // On, as the UI's default; the UI sends the saved choice at start.
        Self { enabled: AtomicBool::new(true), held: AtomicBool::new(false), request: Mutex::new(Request::default()) }
    }

    /// The user's choice. Takes effect at the next `update`.
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    /// Hold or release the request for the current state (cheap when nothing changes).
    pub fn update(&self, vehicle_connected: bool) {
        let want = wanted(self.enabled.load(Ordering::Relaxed), vehicle_connected);
        if want == self.held.load(Ordering::Relaxed) {
            return;
        }
        let mut req = self.request.lock().unwrap_or_else(|p| p.into_inner());
        match req.set(want) {
            Ok(()) => {
                self.held.store(want, Ordering::Relaxed);
                log::info!("{}", if want { "keeping Windows awake: a vehicle is connected" } else { "Windows may sleep and lock again" });
            }
            Err(e) => {
                // Not retried every frame: logged once, then treated as done.
                self.held.store(want, Ordering::Relaxed);
                log::warn!("couldn't {} Windows' sleep and lock: {e}", if want { "hold off" } else { "restore" });
            }
        }
    }

    /// Whether Windows is being kept awake now.
    #[cfg(test)]
    pub fn held(&self) -> bool {
        self.held.load(Ordering::Relaxed)
    }
}

#[cfg(windows)]
#[derive(Default)]
struct Request {
    handle: Option<isize>,
}

#[cfg(windows)]
impl Request {
    fn set(&mut self, on: bool) -> Result<(), String> {
        use windows_sys::Win32::System::Power::{
            PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired, PowerSetRequest,
        };
        use windows_sys::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
        use windows_sys::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};

        let handle = match self.handle {
            Some(h) => h as windows_sys::Win32::Foundation::HANDLE,
            None => {
                // Shown by `powercfg /requests`. Windows copies the text.
                let mut reason: Vec<u16> = "MCS: a vehicle is connected".encode_utf16().chain([0]).collect();
                let ctx = REASON_CONTEXT {
                    Version: POWER_REQUEST_CONTEXT_VERSION,
                    Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
                    Reason: REASON_CONTEXT_0 { SimpleReasonString: reason.as_mut_ptr() },
                };
                // SAFETY: `ctx` and the string it points to live for the call.
                let h = unsafe { PowerCreateRequest(&ctx) };
                if h.is_null() || h as isize == -1 {
                    return Err(format!("PowerCreateRequest failed ({})", std::io::Error::last_os_error()));
                }
                self.handle = Some(h as isize);
                h
            }
        };
        for kind in [PowerRequestDisplayRequired, PowerRequestSystemRequired] {
            // SAFETY: `handle` is a power request this object created and still owns.
            let ok = unsafe { if on { PowerSetRequest(handle, kind) } else { PowerClearRequest(handle, kind) } };
            if ok == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
impl Drop for Request {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            // SAFETY: closing the handle this object created; Windows drops its requests with it.
            unsafe { windows_sys::Win32::Foundation::CloseHandle(h as windows_sys::Win32::Foundation::HANDLE) };
        }
    }
}

#[cfg(not(windows))]
#[derive(Default)]
struct Request;

#[cfg(not(windows))]
impl Request {
    fn set(&mut self, _on: bool) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_only_while_ticked_and_connected() {
        assert!(!wanted(false, true));
        assert!(!wanted(true, false));
        assert!(wanted(true, true));

        let k = KeepAwake::new();
        k.update(true);
        assert!(k.held(), "on by default");
        k.set_enabled(false);
        k.update(true);
        assert!(!k.held(), "unticked");
        k.update(false);
        k.set_enabled(true);
        k.update(false);
        assert!(!k.held(), "no vehicle");
        k.update(true);
        assert!(k.held());
        k.update(true); // nothing changes
        assert!(k.held());
        k.update(false);
        assert!(!k.held(), "vehicle gone");
        k.update(true);
        k.set_enabled(false);
        k.update(true);
        assert!(!k.held(), "unticked while connected");
    }
}
