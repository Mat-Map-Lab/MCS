//! Pop-out windows: their size (`resize_popout`) and "keep on top".
//!
//! Size: a pop-out of a panel with a size of its own (Link Stats, Quick…) is fitted to it
//! (shell/popoutFit.ts), kept on its monitor.
//!
//! Keep on top (the 📌 button in a pop-out's tab bar, GroupActions.tsx): a pinned pop-out stays
//! above the main MCS window (and every other window), so clicking the map doesn't send Link
//! Stats behind it.
//!
//! Pinned pop-outs stack in the order they were popped out: the newest on top. Windows raises a
//! topmost window that is clicked above the others, so the order is put back whenever a pinned
//! pop-out is pinned or gets the focus (`restack`).
//!
//! The pop-out order is the number in the window's label (`popout-<n>`, counted up as they open,
//! lib.rs). The UI finds a pop-out's label in `window.__MCS_WINDOW_LABEL__`, set in every pop-out
//! by an initialization script (`create_popout_window`).

use std::collections::BTreeMap;
use std::sync::Mutex;

use tauri::{AppHandle, Manager, WebviewWindow};

/// Pinned pop-outs by their number (creation order), oldest first.
static PINNED: Mutex<BTreeMap<usize, String>> = Mutex::new(BTreeMap::new());

/// `popout-12` → 12.
pub fn popout_number(label: &str) -> Option<usize> {
    label.strip_prefix(crate::POPOUT_PREFIX)?.parse().ok()
}

/// The pinned labels, oldest pop-out first (the order `restack` raises them in).
fn pinned_order() -> Vec<String> {
    PINNED.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect()
}

/// Pin (or unpin) one pop-out. Returns the pinned labels in stacking order (oldest first).
fn set_pinned(label: &str, on: bool) -> Option<Vec<String>> {
    let n = popout_number(label)?;
    let mut pinned = PINNED.lock().unwrap_or_else(|e| e.into_inner());
    if on {
        pinned.insert(n, label.to_owned());
    } else {
        pinned.remove(&n);
    }
    Some(pinned.values().cloned().collect())
}

/// A pop-out closed: forget it.
pub fn forget(label: &str) {
    if let Some(n) = popout_number(label) {
        PINNED.lock().unwrap_or_else(|e| e.into_inner()).remove(&n);
    }
}

/// A pop-out got the focus: if it is pinned, put the pinned ones back in pop-out order.
pub fn focused(app: &AppHandle, label: &str) {
    let order = pinned_order();
    if order.iter().any(|l| l == label) {
        restack(app, &order);
    }
}

/// The 📌 button: keep a pop-out window above the others (or stop).
#[tauri::command]
pub async fn set_popout_on_top(app: AppHandle, label: String, on: bool) -> Result<(), String> {
    let window = app.get_webview_window(&label).ok_or("That pop-out window has closed.")?;
    let order = set_pinned(&label, on).ok_or("Only pop-out windows can be kept on top.")?;
    // Tauri's own flag too, so it knows the window's state (it doesn't reorder a window that
    // already has it: `restack` does that).
    window.set_always_on_top(on).map_err(|e| e.to_string())?;
    if on {
        restack(&app, &order);
    }
    Ok(())
}

/// Size a pop-out's page area to `width` × `height` physical pixels, no bigger than its monitor's
/// work area, moved up / left if it would hang off the bottom / right.
#[tauri::command]
pub async fn resize_popout(app: AppHandle, label: String, width: u32, height: u32) -> Result<(), String> {
    if popout_number(&label).is_none() {
        return Err("Only pop-out windows are sized this way.".into());
    }
    let window = app.get_webview_window(&label).ok_or("That pop-out window has closed.")?;
    let e = |e: tauri::Error| e.to_string();
    // The frame (title bar, borders) around the page.
    let (outer, inner) = (window.outer_size().map_err(e)?, window.inner_size().map_err(e)?);
    let (frame_w, frame_h) = (outer.width.saturating_sub(inner.width), outer.height.saturating_sub(inner.height));
    let (mut width, mut height) = (width, height);
    if let Some(monitor) = window.current_monitor().map_err(e)? {
        let area = monitor.work_area();
        width = width.min(area.size.width.saturating_sub(frame_w));
        height = height.min(area.size.height.saturating_sub(frame_h));
        let pos = window.outer_position().map_err(e)?;
        let right = area.position.x + area.size.width as i32;
        let bottom = area.position.y + area.size.height as i32;
        let x = pos.x.min(right - (width + frame_w) as i32).max(area.position.x);
        let y = pos.y.min(bottom - (height + frame_h) as i32).max(area.position.y);
        if (x, y) != (pos.x, pos.y) {
            window.set_position(tauri::PhysicalPosition::new(x, y)).map_err(e)?;
        }
    }
    window.set_size(tauri::PhysicalSize::new(width, height)).map_err(e)
}

/// What a pop-out's title bar asks of its window. Pop-outs have no Windows title bar (MCS draws
/// one with 📌 ⇲ ▾ in it: shell/PopoutTitleBar.tsx); closing goes through the page (`window.close()`,
/// which returns the panel to MCS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum PopoutWindowAction {
    /// Move the window with the mouse (sent on a press on the title bar; Windows Snap still works).
    Drag,
    Minimize,
    /// Maximize, or restore if it is maximized.
    ToggleMaximize,
}

/// A pop-out's title bar: drag, minimize, maximize / restore. Returns whether it is maximized now.
#[tauri::command]
pub async fn popout_window(app: AppHandle, label: String, action: PopoutWindowAction) -> Result<bool, String> {
    if popout_number(&label).is_none() {
        return Err("Only pop-out windows have this title bar.".into());
    }
    let window = app.get_webview_window(&label).ok_or("That pop-out window has closed.")?;
    let e = |e: tauri::Error| e.to_string();
    match action {
        PopoutWindowAction::Drag => window.start_dragging().map_err(e)?,
        PopoutWindowAction::Minimize => window.minimize().map_err(e)?,
        PopoutWindowAction::ToggleMaximize => {
            if window.is_maximized().map_err(e)? {
                window.unmaximize().map_err(e)?;
            } else {
                window.maximize().map_err(e)?;
            }
        }
    }
    window.is_maximized().map_err(e)
}

/// Raise every pinned pop-out to the top of the topmost windows, oldest first, so the newest ends
/// on top. Without taking the focus, and without waiting for the windows' thread.
fn restack(app: &AppHandle, order: &[String]) {
    for label in order {
        // Unpinned since `order` was taken (another 📌 click meanwhile): leave it behind.
        if !pinned_order().contains(label) {
            continue;
        }
        if let Some(window) = app.get_webview_window(label) {
            raise_topmost(&window);
        }
    }
}

#[cfg(windows)]
fn raise_topmost(window: &WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_TOPMOST, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos};
    let Ok(hwnd) = window.hwnd() else { return };
    // SAFETY: a window handle Tauri owns and keeps alive while `window` is held; SetWindowPos only
    // reorders it (async: posted to its thread, in the order sent).
    unsafe {
        SetWindowPos(hwnd.0, HWND_TOPMOST, 0, 0, 0, 0, SWP_ASYNCWINDOWPOS | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

#[cfg(not(windows))]
fn raise_topmost(window: &WebviewWindow) {
    let _ = window.set_always_on_top(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_pop_outs_stack_in_pop_out_order() {
        assert_eq!(popout_number("popout-12"), Some(12));
        assert_eq!(popout_number("main"), None);
        assert_eq!(set_pinned("main", true), None);
        // Pinned newest first, still stacked oldest first (the newest raised last, on top).
        set_pinned("popout-10", true);
        set_pinned("popout-9", true);
        assert_eq!(set_pinned("popout-2", true).unwrap(), ["popout-2", "popout-9", "popout-10"]);
        assert_eq!(set_pinned("popout-9", false).unwrap(), ["popout-2", "popout-10"]);
        forget("popout-2");
        forget("popout-10");
        assert!(pinned_order().is_empty());
    }
}
