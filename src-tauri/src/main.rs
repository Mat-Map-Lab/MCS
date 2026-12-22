// Prevents an extra console window on Windows in release builds. Do not remove.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Dev builds (`npm run tauri dev`) open the WebView2 debug port here, on 127.0.0.1 only, so a
/// script or an agent can attach to the session that's running (`MCS_CDP_PORT=9333 node e2e/drive.ts`,
/// `.agents/skills/drive-mcs`). Not 9334: that one is `launch.mjs`'s throwaway instances'.
#[cfg(debug_assertions)]
const DEV_DEBUG_PORT: u16 = 9333;

fn main() {
    // Only when nothing else asked for browser arguments (launch.mjs gives its own; set the
    // variable empty to start without the port). Release builds never open it.
    #[cfg(debug_assertions)]
    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        // SAFETY: the first thing main does, before any other thread exists.
        unsafe { std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", format!("--remote-debugging-port={DEV_DEBUG_PORT}")) };
    }
    mcs_lib::run()
}
