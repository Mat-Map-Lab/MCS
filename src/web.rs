//! MCS in a web page (packaging/web/): the program main.rs starts, in the page's canvas.

use std::sync::Arc;
use std::time::{Duration, Instant};

use mcs_param_docs::param_meta;
use mcs_vehicle::demo;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::page_link;
use wasm_bindgen::prelude::*;

use crate::debug::syslog::Level;
use crate::dock::Dock;
use crate::messages::Inbox;
use crate::params::docs;
use crate::platform::{self, Next, Worker};
use crate::reopen::{End, Lent};
use crate::trial::Trial;
use crate::{App, Options, Sources, gpu_setup};

/// Opens in the page and returns at once: the browser draws from then on.
#[expect(clippy::unnecessary_wraps, reason = "as the desktop's")]
pub fn run(mut options: Options, hub: Arc<Hub>, inbox: Inbox, sources: Sources) -> eframe::Result {
    let web = eframe::WebOptions {
        wgpu_options: gpu_setup(true),
        depth_buffer: 24, // gpu::STENCIL
        ..Default::default()
    };
    tell_the_page_of_a_panic();
    platform::offer_saved();
    wasm_bindgen_futures::spawn_local(async move {
        let Some(canvas) = canvas() else { return };
        let runner = eframe::WebRunner::new();
        let dock = Dock::new(crate::settings::layout_file());
        // One window, for as long as the page is open.
        let lent = Lent {
            lasting: Box::leak(Box::new(None)),
            trial: Box::leak(Box::new(Trial::take(&mut options))),
            end: Box::leak(Box::new(End::default())),
            failed: false,
        };
        let create = move |cc: &eframe::CreationContext<'_>| -> Result<Box<dyn eframe::App>, _> {
            Ok(Box::new(App::new(cc, options, hub, inbox, sources, dock, lent)?))
        };
        let started = runner.start(canvas, web, Box::new(create)).await;
        said(started.as_ref().err());
        keep_when_hidden(&runner);
        // It goes on for as long as the page is open.
        std::mem::forget(runner);
    });
    Ok(())
}

/// The demo's vehicle: in this page, connected from the start.
pub fn start_demo(hub: &Hub) {
    let added = param_meta::add(&docs::folder(), Firmware::ArduPlane, demo::VERSION, demo::DOCS);
    if let Err(e) = added.and_then(|()| hub.connect(LinkConfig::Demo)) {
        log::error!("the demo's vehicle: {e}");
    }
    let step = || {
        demo::pump();
        Next::At(Instant::now() + Duration::from_millis(20))
    };
    Worker::start("demo", step).detach();
}

/// The vehicle of the MCS that serves this page.
pub fn start_remote(hub: &Arc<Hub>, ctx: &eframe::egui::Context) {
    let (hub, ctx) = (hub.clone(), ctx.clone());
    let step = move || {
        // Its state shows in the top bar.
        if page_link::step(&hub) {
            ctx.request_repaint();
        }
        demo::pump();
        Next::At(Instant::now() + Duration::from_millis(20))
    };
    Worker::start("link", step).detach();
}

/// A page is never told that it is closed, only that it isn't seen any more: keep everything then.
fn keep_when_hidden(runner: &eframe::WebRunner) {
    let Some(window) = web_sys::window() else { return };
    let runner = runner.clone();
    let hidden = Closure::<dyn Fn()>::new(move || {
        if web_sys::window().and_then(|w| w.document()).is_some_and(|d| d.hidden())
            && let Some(mut app) = runner.app_mut::<App<'static>>()
        {
            app.put_away();
        }
    });
    let f = hidden.as_ref().unchecked_ref();
    let document = window.document();
    let _ = document.map(|d| d.add_event_listener_with_callback("visibilitychange", f));
    let _ = window.add_event_listener_with_callback("pagehide", f);
    hidden.forget();
}

/// A line of the system log, for the browser's own console.
pub fn console(level: Level, target: &str, text: &str) {
    let line = format!("{target}: {text}").into();
    match level {
        Level::Error => web_sys::console::error_1(&line),
        Level::Warn => web_sys::console::warn_1(&line),
        _ => web_sys::console::log_1(&line),
    }
}

/// A panic ends the program here: nothing can be caught, so the page has to say it.
fn tell_the_page_of_a_panic() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        before(info);
        let of = web_sys::CustomEventInit::new();
        of.set_detail(&info.to_string().into());
        if let (Some(w), Ok(e)) = (web_sys::window(), web_sys::CustomEvent::new_with_event_init_dict("mcs-stopped", &of)) {
            let _ = w.dispatch_event(&e);
        }
    }));
}

fn canvas() -> Option<web_sys::HtmlCanvasElement> {
    web_sys::window()?.document()?.get_element_by_id("mcs")?.dyn_into().ok()
}

/// The page's own note goes, or says why there is no MCS.
fn said(problem: Option<&JsValue>) {
    let Some(note) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("note")) else {
        return;
    };
    let Some(e) = problem else { return note.remove() };
    let e = e.as_string().unwrap_or_else(|| format!("{e:?}"));
    log::error!("MCS could not start in this browser: {e}");
    let text = mcs_ui::tr!("MCS could not start in this browser. It needs WebGL 2 or WebGPU. ({error})", error = e);
    note.set_text_content(Some(&mcs_ui::bidi::unmarked(&text)));
}
