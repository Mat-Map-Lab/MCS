//! A run by script (`--do`, `--screenshot`): it goes on in the next window when one fails.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::CreationContext;
use eframe::egui::{Context, RawInput, ViewportCommand, ViewportId};

use crate::Options;
use crate::on_screen::OnScreen;
use crate::script::Script;

#[derive(Default)]
pub(crate) struct Trial {
    pub script: Option<Script>,
    pub screenshot: Option<PathBuf>,
    texts: Option<PathBuf>,
    /// When this window was asked for the picture.
    asked: Option<Instant>,
}

impl Trial {
    pub fn take(o: &mut Options) -> Self {
        Self {
            script: o.script.take(),
            screenshot: o.screenshot.take(),
            texts: o.texts.take(),
            asked: None,
        }
    }

    pub fn is_on(&self) -> bool {
        self.script.is_some() || self.screenshot.is_some()
    }

    /// In a window just opened.
    pub fn follow(&mut self, cc: &CreationContext<'_>) -> OnScreen {
        if self.screenshot.is_some()
            && let Some(gpu) = &cc.wgpu_render_state
        {
            // egui-wgpu 0.38 reads the picture back on a thread of its own, which it never waits for. The
            // last to drop the device would unload the graphics driver there, as `main` ends: on Linux that
            // crashed now and then (SIGSEGV in Mesa's exit handlers). So the device stays until the end.
            std::mem::forget(gpu.device.clone());
        }
        let ctx = &cc.egui_ctx;
        // Given to the window before this one: not a second time.
        self.was_read();
        self.asked = None;
        if self.texts.is_some() || self.script.is_some() {
            OnScreen::follow(ctx)
        } else {
            OnScreen::default()
        }
    }

    pub fn was_read(&mut self) {
        if let Some(s) = &mut self.script {
            s.was_read();
        }
    }

    pub fn feed(&mut self, ctx: &Context, input: &mut RawInput, on_screen: &OnScreen) {
        if self.is_on() {
            // Behind other windows too: a hidden one isn't drawn, and the script would wait forever.
            // It holds for one frame.
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
        }
        if let Some(s) = self.script.as_mut().filter(|_| input.viewport_id == ViewportId::ROOT) {
            s.feed(ctx, input, on_screen);
        }
    }

    /// At the end of a frame: take the picture when it is time, and close. `opened`: this window.
    pub fn go_on(&mut self, ctx: &Context, opened: Instant, on_screen: &OnScreen) {
        if self.script.is_some() {
            ctx.request_repaint_after(Duration::from_millis(20));
        }
        let Some(path) = self.screenshot.clone() else { return };
        ctx.request_repaint_after(Duration::from_millis(100));
        let ready = self.script.as_ref().map_or(opened.elapsed() > Duration::from_secs(8), Script::is_done);
        // It stays asked for until the window closes with it saved: a picture can get lost.
        const LOST: Duration = Duration::from_secs(10);
        if ready && self.asked.is_none_or(|at| at.elapsed() > LOST) {
            self.asked = Some(Instant::now());
            let (texts, on_screen, close) = (self.texts.clone(), on_screen.clone(), ctx.clone());
            ctx.request_screenshot(move |shot| {
                save_png(&path, &shot);
                if let Some(file) = &texts
                    && let Err(e) = on_screen.save(file)
                {
                    log::error!("the texts on screen were not saved in {}: {e}", file.display());
                }
                close.send_viewport_cmd(ViewportCommand::Close);
            });
        }
    }
}

fn save_png(path: &Path, shot: &eframe::egui::ColorImage) {
    let [w, h] = shot.resolution();
    let bytes: Vec<u8> = shot.pixels().iter().flat_map(|c| c.to_array()).collect();
    if let Err(e) = image::save_buffer(path, &bytes, w as u32, h as u32, image::ColorType::Rgba8) {
        eprintln!("screenshot not saved in {}: {e}", path.display());
    }
}
