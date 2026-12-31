//! The main window: where it was left, kept between runs (in the layout's file), and what Windows
//! knows MCS as.

use eframe::egui::{self, Vec2, vec2};
use serde::{Deserialize, Serialize};

/// As the installer's shortcuts have it (`APP_ID` in packaging/windows/installer.nsi): Windows puts
/// MCS's windows with its pinned shortcut however it was started, such as by opening a plan.
#[cfg(windows)]
const APP_ID: windows::core::PCWSTR = windows::core::w!("com.mcs.app");

const MIN: Vec2 = vec2(800.0, 560.0);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Window {
    /// Inside its frame and not maximized, in points.
    pub size: Vec2,
    pub maximized: bool,
    /// Its frame's top left corner when not maximized, in the desktop's pixels: one place, whatever
    /// each monitor's scaling. Only on Windows; elsewhere the window manager finds a place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[i32; 2]>,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            size: vec2(1440.0, 900.0),
            maximized: true,
            at: None,
        }
    }
}

impl Window {
    /// For pictures and benchmarks: always the same.
    pub fn fixed() -> Self {
        Self {
            size: vec2(1600.0, 900.0),
            maximized: false,
            at: None,
        }
    }

    pub fn note(&mut self, ctx: &egui::Context) {
        let (inner, outer, maximized, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false))
        });
        if minimized {
            return;
        }
        self.maximized = maximized;
        if maximized {
            return;
        }
        if let Some(r) = inner {
            self.size = r.size();
        }
        if let Some(r) = outer.filter(|_| cfg!(windows)) {
            let p = r.min * ctx.pixels_per_point();
            self.at = Some([p.x.round() as i32, p.y.round() as i32]);
        }
    }

    pub fn builder(self) -> egui::ViewportBuilder {
        let b = egui::ViewportBuilder::default()
            .with_inner_size(self.size.max(MIN))
            .with_min_inner_size(MIN)
            .with_maximized(self.maximized)
            // MCS draws its own title bar (`popout_bar`).
            .with_decorations(false);
        #[cfg(windows)]
        if let Some(at) = self.at.and_then(on_desktop) {
            return b.with_position(at);
        }
        b
    }

    /// Once the window is there, not yet shown: exactly where it was. The builder's place is in
    /// points of the monitor the window is made on, which Windows chooses.
    #[cfg(windows)]
    pub fn put(self, cc: &eframe::CreationContext<'_>) {
        use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos};
        let Some([x, y]) = self.at.filter(|at| !self.maximized && on_desktop(*at).is_some()) else {
            return;
        };
        let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) else {
            return;
        };
        // SAFETY: eframe's own window, which outlives `cc`; called on its thread.
        let r = unsafe { SetWindowPos(HWND(h.hwnd.get() as _), None, x, y, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER) };
        if let Err(e) = r {
            log::warn!("the window's place: {e}");
        }
    }

    #[cfg(not(windows))]
    pub fn put(self, _cc: &eframe::CreationContext<'_>) {}
}

/// The place in points of the main monitor, if its title bar can still be reached: not when that
/// monitor is gone.
#[cfg(windows)]
fn on_desktop([x, y]: [i32; 2]) -> Option<egui::Pos2> {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint, MonitorFromRect};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    // Well inside the frame, and enough of it to grab.
    let bar = RECT {
        left: x.saturating_add(60),
        top: y.saturating_add(10),
        right: x.saturating_add(200),
        bottom: y.saturating_add(30),
    };
    // SAFETY: plain values in, and two numbers out.
    let dpi = unsafe {
        if MonitorFromRect(&bar, MONITOR_DEFAULTTONULL).is_invalid() {
            return None;
        }
        let main = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let (mut dpi, mut same) = (96, 96);
        GetDpiForMonitor(main, MDT_EFFECTIVE_DPI, &mut dpi, &mut same).ok()?;
        dpi
    };
    Some(egui::pos2(x as f32, y as f32) * (96.0 / dpi.max(1) as f32))
}

/// The part of the desktop windows may cover (not the taskbar), on the monitor `near` is on. In
/// pixels; not known elsewhere than on Windows.
#[cfg(windows)]
pub fn work_area(near: egui::Rect) -> Option<egui::Rect> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect};
    let near = RECT {
        left: near.left() as i32,
        top: near.top() as i32,
        right: near.right() as i32,
        bottom: near.bottom() as i32,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a plain value in, and a struct of the size it says out.
    let known = unsafe { GetMonitorInfoW(MonitorFromRect(&near, MONITOR_DEFAULTTONEAREST), &mut info) }.as_bool();
    let r = info.rcWork;
    known.then(|| egui::Rect::from_min_max(egui::pos2(r.left as f32, r.top as f32), egui::pos2(r.right as f32, r.bottom as f32)))
}

#[cfg(not(windows))]
pub fn work_area(_near: egui::Rect) -> Option<egui::Rect> {
    None
}

/// Before the first window, and before anything asks where monitors are.
#[cfg(not(target_arch = "wasm32"))]
pub fn prepare() {
    #[cfg(windows)]
    {
        use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
        use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
        // SAFETY: constants. The first fails harmlessly when it was already set; the window
        // library sets the same.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            if let Err(e) = SetCurrentProcessExplicitAppUserModelID(APP_ID) {
                log::warn!("the taskbar's name for MCS: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(w: &mut Window, info: egui::ViewportInfo) {
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.viewports.insert(egui::ViewportId::ROOT, info);
        ctx.run_ui(input, |ui| w.note(ui.ctx())).textures_delta.clear();
    }

    #[test]
    fn keeps_the_size_and_place_it_has_when_not_maximized() {
        let mut w = Window::default();
        assert!(w.maximized, "at first");
        let rect = |x, y, w, h| Some(egui::Rect::from_min_size(egui::pos2(x, y), vec2(w, h)));
        let info = |maximized, minimized, x| egui::ViewportInfo {
            native_pixels_per_point: Some(1.5),
            inner_rect: rect(x, 30.0, 1000.0, 700.0),
            outer_rect: rect(x, 0.0, 1000.0, 730.0),
            maximized: Some(maximized),
            minimized: Some(minimized),
            ..Default::default()
        };
        seen(&mut w, info(false, false, -400.0));
        let at = cfg!(windows).then_some([-600, 0]);
        let left = Window {
            size: vec2(1000.0, 700.0),
            maximized: false,
            at,
        };
        assert_eq!(w, left);
        seen(&mut w, info(true, false, 0.0));
        assert_eq!(w, Window { maximized: true, ..left });
        seen(&mut w, info(false, true, -32000.0));
        assert_eq!(w, Window { maximized: true, ..left }, "minimized says nothing");
    }

    #[test]
    fn reads_what_an_earlier_version_saved() {
        let w: Window = serde_json::from_str(r#"{"size":{"x":900.0,"y":600.0},"maximized":false}"#).unwrap();
        assert_eq!((w.size, w.maximized, w.at), (vec2(900.0, 600.0), false, None));
    }

    #[cfg(windows)]
    #[test]
    fn not_put_where_no_monitor_is() {
        assert_eq!(on_desktop([1_000_000, 1_000_000]), None);
        assert_eq!(on_desktop([i32::MAX, i32::MIN]), None);
    }
}
