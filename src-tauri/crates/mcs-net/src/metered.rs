//! Is the connection metered (Windows' "metered connection", a phone's hotspot)? Then large
//! downloads ask first (RFC #148). From `GetNetworkConnectivityHint` (Windows 10 2004 and later,
//! looked up at run time so older Windows still starts: there, never metered). Asked at most every
//! few seconds.

use std::sync::Mutex;
use std::time::{Duration, Instant};

const FRESH: Duration = Duration::from_secs(10);

static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// The connection is metered (its cost is fixed or variable, or it is roaming or over its limit).
pub fn metered() -> bool {
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, m)) = *last {
        if at.elapsed() < FRESH {
            return m;
        }
    }
    let m = ask_windows();
    *last = Some((Instant::now(), m));
    m
}

#[cfg(windows)]
fn ask_windows() -> bool {
    use windows_sys::Win32::Networking::WinSock::{NL_NETWORK_CONNECTIVITY_HINT, NetworkConnectivityCostHintFixed, NetworkConnectivityCostHintVariable};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    type Hint = unsafe extern "system" fn(*mut NL_NETWORK_CONNECTIVITY_HINT) -> u32;
    let dll: Vec<u16> = "iphlpapi.dll\0".encode_utf16().collect();
    // SAFETY: a system DLL loaded by name; the function's signature is the documented one.
    unsafe {
        let lib = LoadLibraryW(dll.as_ptr());
        if lib.is_null() {
            return false;
        }
        let Some(f) = GetProcAddress(lib, c"GetNetworkConnectivityHint".as_ptr().cast()) else { return false };
        let f: Hint = std::mem::transmute(f);
        let mut hint: NL_NETWORK_CONNECTIVITY_HINT = std::mem::zeroed();
        if f(&mut hint) != 0 {
            return false;
        }
        let cost = hint.ConnectivityCost;
        cost == NetworkConnectivityCostHintFixed || cost == NetworkConnectivityCostHintVariable || hint.Roaming != 0 || hint.OverDataLimit != 0
    }
}

#[cfg(not(windows))]
fn ask_windows() -> bool {
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn answers_without_failing() {
        // Whatever this PC's connection is: the call works and is cached.
        let a = super::metered();
        assert_eq!(super::metered(), a);
    }
}
