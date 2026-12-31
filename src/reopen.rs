//! One window after another (#311). When the window fails (a panic outside the parts `guard`
//! catches, such as while it is painted; an error or the loss of the graphics device), only it goes:
//! the link, the recording and what works beside them (`lasting`) go on, and a new window opens with
//! a graphics device of its own, at once, then after 2 s, then after 5 s. The fourth failure in a row
//! opens the recovery page instead. 5 minutes without one start the count again.
//!
//! Nothing is done a second time: what was clicked or being asked in the window is gone with it.
//!
//! Tried on Windows (eframe 0.38, wgpu 30). Without a panic the window is closed as usual
//! ([`End::closes`]); one that panics is dropped while unwinding, which winit passes on to `run`.

// A page in a browser has one window, never another.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use std::cell::Cell;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{Context, ViewportCommand};
use eframe::egui_wgpu::wgpu;
use mcs_ui::tries::{FORGET, WAITS};

use crate::lasting::Lasting;
use crate::trial::Trial;

/// Where the window itself stops what lasts as MCS closes: `run` may not come back there (Quit on
/// macOS ends the program; a page has no `run`). Elsewhere `run` does, once it knows how the window ended.
pub(crate) const STOPS_IN_WINDOW: bool = cfg!(any(target_os = "macos", target_arch = "wasm32"));

/// What a window is lent by `run`, which outlives it.
pub(crate) struct Lent<'a> {
    pub lasting: &'a mut Option<Lasting>,
    pub trial: &'a mut Trial,
    pub end: &'a End,
    /// The window before this one failed; not: the user came from the recovery page.
    pub failed: bool,
}

/// How the window now open ends.
#[derive(Default)]
pub(crate) struct End {
    /// Why it failed; noted on any thread.
    broke: Arc<Mutex<Option<String>>>,
    /// The user closed it: MCS ends.
    closed: Cell<bool>,
    /// From the recovery page back to MCS; true: with the default layouts.
    leave: Cell<Option<bool>>,
}

impl End {
    /// An error of the graphics device marks the window as broken; unhandled, wgpu panics.
    pub fn watch(&self, cc: &eframe::CreationContext<'_>) {
        let Some(gpu) = &cc.wgpu_render_state else { return };
        let note = |broke: &Arc<Mutex<Option<String>>>, ctx: &Context, why: String| {
            let mut broke = broke.lock().unwrap_or_else(PoisonError::into_inner);
            // The first says why; each frame until it closes may have more.
            if broke.is_none() {
                log::error!("the window's graphics failed: {why}");
                *broke = Some(why);
                ctx.request_repaint();
            }
        };
        let (broke, ctx) = (self.broke.clone(), cc.egui_ctx.clone());
        gpu.device
            .on_uncaptured_error(Arc::new(move |e: wgpu::Error| note(&broke, &ctx, e.to_string())));
        let (broke, ctx) = (self.broke.clone(), cc.egui_ctx.clone());
        gpu.device.set_device_lost_callback(move |why, text| {
            // Destroyed: with the window it belonged to.
            if why != wgpu::DeviceLostReason::Destroyed {
                note(&broke, &ctx, format!("the graphics device was lost: {text}"));
            }
        });
    }

    pub fn is_broken(&self) -> bool {
        self.broke.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }

    /// At the start of each frame: a broken window closes, without asking.
    pub fn closes(&self, ctx: &Context) -> bool {
        let ends = self.is_broken() || self.leave.get().is_some();
        if ends {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            ctx.request_repaint();
        }
        ends
    }

    /// In `on_exit`: whether MCS ends with this window.
    pub fn is_the_last(&self) -> bool {
        let last = !self.is_broken() && self.leave.get().is_none();
        if last {
            self.closed.set(true);
        }
        last
    }

    pub fn open_mcs(&self, default_layouts: bool) {
        self.leave.set(Some(default_layouts));
    }
}

/// What the recovery page says of the failures.
#[derive(Clone, Default)]
pub(crate) struct Why {
    pub times: usize,
    pub last: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Page {
    Mcs,
    Recovery,
}

/// The failures in a row.
#[derive(Default)]
struct Failures {
    mcs: usize,
    recovery: usize,
}

impl Failures {
    /// `page` failed, `good` after the failure before it (or the start), on whichever page: what opens
    /// next, and after how long.
    fn next(&mut self, page: Page, good: Duration) -> (Page, Duration) {
        if good >= FORGET {
            *self = Self::default();
        }
        let longest = WAITS.last().copied().unwrap_or_default();
        if page == Page::Recovery {
            // Tried for as long as it takes: there is nothing simpler to open.
            self.recovery += 1;
            return (page, WAITS.get(self.recovery - 1).copied().unwrap_or(longest));
        }
        self.mcs += 1;
        match WAITS.get(self.mcs - 1) {
            Some(wait) => (Page::Mcs, *wait),
            None => {
                self.recovery = 0;
                (Page::Recovery, Duration::ZERO)
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use desktop::run;

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use std::any::Any;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use mcs_vehicle::hub::Hub;

    use super::*;
    use crate::dock::{Dock, Screen};
    use crate::messages::Inbox;
    use crate::recovery::Recovery;
    use crate::window::{self, Window};
    use crate::{App, Options, Sources, gpu_setup, map_view, settings};

    /// Open the window, and another when it fails; returns when the user closes it. On Windows and
    /// Linux any thread may call it.
    pub fn run(mut options: Options, hub: Arc<Hub>, inbox: Inbox, sources: Sources) -> eframe::Result {
        window::prepare();
        let mut trial = Trial::take(&mut options);
        let (bench, fixed) = (options.bench.is_some(), options.bench.is_some() || trial.screenshot.is_some());
        let by_script = trial.is_on();
        let mut lasting = None;
        let mut failures = Failures::default();
        let mut failed_at = Instant::now();
        let mut why = Why::default();
        let mut page = Page::Mcs;
        let mut default_layouts = false;
        let mut failed = false;
        loop {
            let mut dock = if bench { Dock::map_only() } else { Dock::new(settings::layout_file()) };
            if std::mem::take(&mut default_layouts) {
                // Not the user's own screens, nor which are shown: only what may break MCS again as it opens.
                Screen::all().for_each(|s| dock.reset_layout(s));
                dock.screen = Screen::first();
                dock.save();
                map_view::all_in_2d();
            }
            let place = if fixed { Window::fixed() } else { dock.window };
            let native = native(&options, place, page);
            let end = End::default();
            let lent = Lent {
                lasting: &mut lasting,
                trial: &mut trial,
                end: &end,
                failed,
            };
            let (o, hub, inbox, sources, why_now) = (options.clone(), hub.clone(), inbox.clone(), sources.clone(), why.clone());
            let ended = catch_unwind(AssertUnwindSafe(|| {
                eframe::run_native(
                    "MCS",
                    native,
                    Box::new(move |cc| {
                        place.put(cc);
                        lent.end.watch(cc);
                        Ok(match page {
                            Page::Mcs => Box::new(App::new(cc, o, hub, inbox, sources, dock, lent)?) as Box<dyn eframe::App>,
                            Page::Recovery => Box::new(Recovery::new(cc, &o, &hub, &inbox, &sources, lent, why_now)),
                        })
                    }),
                )
            }));
            if let Some(defaults) = end.leave.get() {
                log::info!("the recovery page opens MCS again");
                (page, default_layouts, failed) = (Page::Mcs, defaults, false);
                continue;
            }
            let broke = end.broke.lock().unwrap_or_else(PoisonError::into_inner).take();
            let text = match how_it_ended(end.closed.get(), broke, ended) {
                Ended::Closed => break,
                // It never opened: MCS can't run here.
                Ended::Error(e) if lasting.is_none() => return Err(e),
                Ended::Error(e) => e.to_string(),
                Ended::Failed(text) => text,
            };
            if bench {
                return Err(error(&text));
            }
            let (next, wait) = failures.next(page, failed_at.elapsed());
            failed_at = Instant::now();
            if page == Page::Mcs {
                why.times = failures.mcs;
            }
            why.last = text;
            if let Some(l) = &mut lasting {
                // Started: a new window looks as the last one did, not as the command line has it.
                options = options.again();
                l.window_gone();
                l.commands
                    .inbox
                    .say(3, format!("The MCS window failed ({}). The link goes on.", in_short(&why.last)));
            }
            log::error!("the window failed ({page:?}); next: {next:?} in {} s: {}", wait.as_secs(), why.last);
            (page, failed) = (next, true);
            std::thread::sleep(wait);
        }
        if let Some(l) = &mut lasting {
            if !STOPS_IN_WINDOW {
                l.stop();
            }
            settings::flush();
            l.messages.poll();
        }
        // A script must not take it for a good run.
        if by_script && !why.last.is_empty() {
            return Err(error(&why.last));
        }
        Ok(())
    }

    #[derive(Debug)]
    enum Ended {
        /// By the user.
        Closed,
        /// What eframe gave up with.
        Error(eframe::Error),
        Failed(String),
    }

    /// `closed`: `on_exit` took it for the user's doing, which it can't tell from an error of eframe's.
    fn how_it_ended(closed: bool, broke: Option<String>, ended: std::thread::Result<eframe::Result>) -> Ended {
        match (broke, ended) {
            (None, Ok(Err(e))) => Ended::Error(e),
            (Some(text), Ok(Err(_))) => Ended::Failed(text),
            // Whatever fails as it goes away.
            _ if closed => Ended::Closed,
            (Some(text), _) => Ended::Failed(text),
            (None, Err(panic)) => Ended::Failed(said(&*panic)),
            (None, Ok(Ok(()))) => Ended::Closed,
        }
    }

    #[cfg(test)]
    #[test]
    fn an_error_after_on_exit_is_a_failure_a_panic_is_not() {
        let gave_up = || Ok(Err(error("no surface")));
        assert!(matches!(how_it_ended(true, None, gave_up()), Ended::Error(_)));
        assert!(matches!(how_it_ended(true, Some("lost".into()), gave_up()), Ended::Failed(t) if t == "lost"));
        assert!(matches!(how_it_ended(true, None, Err(Box::new("late"))), Ended::Closed));
        assert!(matches!(how_it_ended(true, None, Ok(Ok(()))), Ended::Closed));
        assert!(matches!(how_it_ended(false, None, Err(Box::new("x"))), Ended::Failed(t) if t == "x"));
        assert!(matches!(how_it_ended(false, Some("lost".into()), Ok(Ok(()))), Ended::Failed(t) if t == "lost"));
    }

    fn error(why: &str) -> eframe::Error {
        eframe::Error::AppCreation(format!("the window failed: {why}").into())
    }

    fn native(o: &Options, place: Window, page: Page) -> eframe::NativeOptions {
        eframe::NativeOptions {
            viewport: place
                .builder()
                .with_app_id("mcs")
                // The recovery page uses as little of MCS as it can: not its title bar either.
                .with_decorations(page == Page::Recovery)
                .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../packaging/icons/128x128.png")).unwrap_or_default()),
            wgpu_options: gpu_setup(o.vsync),
            stencil_buffer: 8, // gpu::STENCIL
            #[cfg(windows)]
            event_loop_builder: Some(Box::new(|b| {
                use winit::platform::windows::EventLoopBuilderExtWindows;
                b.with_any_thread(true);
            })),
            ..Default::default()
        }
    }

    /// The words of a panic (where it was is in the log already).
    fn said(panic: &(dyn Any + Send)) -> String {
        let text = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied());
        text.unwrap_or("a panic").into()
    }
}

/// One line of it. wgpu's errors start with their kind only, and end with what was wrong.
pub(crate) fn in_short(s: &str) -> &str {
    let mut lines = s.lines().map(str::trim).filter(|l| !l.is_empty());
    let line = if s.contains("Caused by:") { lines.next_back() } else { lines.next() };
    line.unwrap_or(s).trim_end_matches('.')
}

/// To try this out, in a debug build, 2 s after a window opened: `MCS_BREAK=frame` (a panic outside
/// the parts), `paint` (one while painting), `gpu` (an invalid command), `device` (a lost one),
/// `recovery` (the recovery page's frame); `paint:4` for the first four times only,
/// `frame:4,recovery:1` for both.
#[allow(clippy::panic)] // what it is for
pub(crate) fn break_on_purpose(ui: &eframe::egui::Ui, opened: Instant, page: Page) {
    const AFTER: Duration = Duration::from_secs(2);
    if !cfg!(debug_assertions) {
        return;
    }
    let left = AFTER.saturating_sub(opened.elapsed());
    if !left.is_zero() {
        ui.ctx().request_repaint_after(left);
        return;
    }
    let due = |name| crate::guard::due(name);
    if page == Page::Recovery {
        if due("recovery") {
            panic!("broken on purpose: the recovery page");
        }
        return;
    }
    if due("frame") {
        panic!("broken on purpose: a frame");
    }
    for how in [Break::Paint, Break::Gpu, Break::Device] {
        // Counted when it is painted: a covered window isn't.
        if crate::guard::to_break(how.name(), false) {
            ui.painter().add(eframe::egui_wgpu::Callback::new_paint_callback(ui.max_rect(), how));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Break {
    Paint,
    Gpu,
    Device,
}

impl Break {
    fn name(self) -> &'static str {
        match self {
            Self::Paint => "paint",
            Self::Gpu => "gpu",
            Self::Device => "device",
        }
    }
}

impl eframe::egui_wgpu::CallbackTrait for Break {
    fn prepare(
        &self,
        device: &wgpu::Device,
        _: &wgpu::Queue,
        _: &eframe::egui_wgpu::ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        _: &mut eframe::egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        match self {
            Self::Paint => {}
            _ if !crate::guard::due(self.name()) => {}
            // Larger than any device allows.
            Self::Gpu => drop(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("broken on purpose"),
                size: 1 << 50,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            })),
            Self::Device => device.destroy(),
        }
        Vec::new()
    }

    #[allow(clippy::panic)] // what it is for
    fn paint(&self, _: eframe::egui::PaintCallbackInfo, _: &mut wgpu::RenderPass<'static>, _: &eframe::egui_wgpu::CallbackResources) {
        if *self == Self::Paint && crate::guard::due(self.name()) {
            panic!("broken on purpose: painting");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn at_once_after_2_and_5_seconds_then_the_recovery_page() {
        let mut f = Failures::default();
        let next: Vec<_> = (0..4).map(|_| f.next(Page::Mcs, S(1))).collect();
        assert_eq!(next, [(Page::Mcs, S(0)), (Page::Mcs, S(2)), (Page::Mcs, S(5)), (Page::Recovery, S(0))]);
        // Left, and MCS fails again: straight back.
        assert_eq!(f.next(Page::Mcs, S(100)), (Page::Recovery, S(0)));
        // 5 good minutes count on the recovery page too, whichever fails next.
        assert_eq!(f.next(Page::Mcs, FORGET), (Page::Mcs, S(0)));
        (0..3).for_each(|_| _ = f.next(Page::Mcs, S(1)));
        assert_eq!(f.next(Page::Recovery, FORGET), (Page::Recovery, S(0)));
        assert_eq!(f.next(Page::Mcs, S(1)), (Page::Mcs, S(0)));
        // After 5 good minutes it counts from the start.
        assert_eq!(f.next(Page::Mcs, FORGET), (Page::Mcs, S(0)));
        assert_eq!(f.next(Page::Mcs, S(1)), (Page::Mcs, S(2)));
    }

    #[test]
    fn the_recovery_page_is_always_tried_again() {
        let mut f = Failures::default();
        (0..4).for_each(|_| _ = f.next(Page::Mcs, S(1)));
        let waits: Vec<_> = (0..5).map(|_| f.next(Page::Recovery, S(1))).collect();
        assert!(waits.iter().all(|w| w.0 == Page::Recovery));
        assert_eq!(waits.iter().map(|w| w.1).collect::<Vec<_>>(), [S(0), S(2), S(5), S(5), S(5)]);
    }

    #[test]
    fn only_a_window_the_user_closed_ends_mcs() {
        let end = End::default();
        assert!(end.is_the_last() && end.closed.get());
        let end = End::default();
        *end.broke.lock().unwrap() = Some("x".into());
        assert!(!end.is_the_last() && !end.closed.get());
        let end = End::default();
        end.open_mcs(false);
        assert!(!end.is_the_last() && !end.closed.get());
        assert_eq!(in_short("Validation Error\n\nCaused by:\n  In X\n    Too large.\n"), "Too large");
    }
}
