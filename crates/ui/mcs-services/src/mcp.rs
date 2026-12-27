//! SETTINGS > AI assistants: whether assistants on this PC may work on the mission open here, and how to
//! set one up. What they can do, and how they reach MCS, is `mcs_mcp`'s; here their calls are done in
//! the plan, between two frames.

use std::path::PathBuf;
use std::time::Instant;

use egui::{Context, Ui};
use mcs_mcp::live::{self, Server};
use mcs_mcp::ops::Ground;
use mcs_pages::setup_screen::{Level, check, note, section, status};
use mcs_planner::analysis::Analysis;
use mcs_planner::plan::Plan;
use mcs_platform::settings::Key;
use mcs_ui::job::Job;

use super::Env;

/// Assistants may read and change the mission open here. Never in a profile: a file from somebody
/// else must not turn it on.
const LIVE: Key<bool> = Key::new("mcp.live.v1", || false);

/// MAV_SEVERITY_INFO.
const INFO: u8 = 6;

#[derive(Default)]
pub struct Mcp {
    server: Option<Server>,
    starting: Job<Server>,
    /// Why it isn't open: not tried again until it is turned off and on.
    failed: Option<String>,
    /// The last change an assistant made, and when.
    last: Option<(Instant, String)>,
    /// Where `mcs-mcp` is, looked up once.
    program: Option<String>,
}

impl Mcp {
    /// Every frame: open or closed as set, and what assistants asked for done.
    pub fn poll(&mut self, env: Env<'_>, plan: &mut Plan, of_plan: &Analysis, ctx: &Context) {
        if let Some(r) = self.starting.take() {
            match r {
                Ok(s) => self.server = Some(s),
                Err(e) => self.failed = Some(e),
            }
        }
        if !LIVE.get() {
            self.close();
            self.failed = None;
            return;
        }
        if self.server.is_none() && !self.starting.busy() && self.failed.is_none() {
            let wake = ctx.clone();
            self.starting.start(ctx, "mcp start", move || {
                let file = live::file().ok_or("this system names no folder for programs' files")?;
                Server::start(file, move || wake.request_repaint()).map_err(|e| e.to_string())
            });
        }
        let Some(server) = &self.server else { return };
        let ground = |p: &Plan| of_plan.ground_of(p).map_or(Ground::Checking, Ground::Checked);
        for what in server.serve(plan, ground) {
            env.commands
                .inbox
                .say(INFO, format!("Mission changed by an AI assistant: {}", what.trim_start_matches("MCP: ")));
            self.last = Some((Instant::now(), what));
            ctx.request_repaint();
        }
    }

    /// Off the UI thread: it takes its file away.
    fn close(&mut self) {
        self.starting.forget();
        if let Some(s) = self.server.take()
            && let Err(e) = mcs_platform::spawn("mcp stop", move || drop(s))
        {
            log::warn!("the assistants' endpoint was closed at once: {e}");
        }
    }

    /// The window closes.
    pub fn stop(&mut self) {
        self.server = None;
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(20, 14)).show(ui, |ui| self.page(ui));
        });
    }

    fn page(&mut self, ui: &mut Ui) {
        note(
            ui,
            "An AI assistant that supports MCP (Model Context Protocol) can plan missions with MCS's own tools: waypoints, fences, rally points and \
             surveys. It can't send anything to a vehicle: look the mission over, then write it yourself.",
        );
        ui.add_space(12.0);
        section(ui, "The mission open here", |ui| {
            let mut on = LIVE.get();
            let about = "Assistants on this PC see the mission as you edit it and can change it. Each change is one step in Undo, named \"MCP: …\". \
                 Off: they can only work on mission files.";
            if check(ui, &mut on, "Let AI assistants read and change the open mission", about) {
                LIVE.set(&on);
                ui.ctx().request_repaint();
            }
            match (&self.failed, &self.server) {
                (Some(e), _) if on => status(ui, Level::Warn, &format!("Could not open it: {e}")),
                (_, Some(_)) if on => status(ui, Level::Ok, "Open to assistants on this PC"),
                _ => status(ui, Level::Off, if on { "Opening…" } else { "Off" }),
            }
            if let Some((when, what)) = &self.last {
                let ago = when.elapsed().as_secs() / 60;
                let ago = if ago == 0 { "just now".into() } else { format!("{ago} min ago") };
                note(ui, &format!("Last change: {}, {ago}", what.trim_start_matches("MCP: ")));
            }
        });
        section(ui, "Set up an assistant", |ui| {
            note(ui, "Add MCS to the assistant's MCP servers. Most take this in their settings file:");
            let program = self.program.get_or_insert_with(program);
            let config = config(program);
            ui.add_space(4.0);
            ui.label(egui::RichText::new(&config).monospace());
            ui.add_space(4.0);
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(config);
            }
        });
    }
}

/// In `bin` beside an installed MCS; beside it in a build folder.
fn program() -> String {
    let name = format!("mcs-mcp{}", std::env::consts::EXE_SUFFIX);
    let folder = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from)).unwrap_or_default();
    let beside = folder.join(&name);
    let path = if beside.is_file() { beside } else { folder.join("bin").join(name) };
    path.display().to_string()
}

fn config(program: &str) -> String {
    let servers = serde_json::json!({ "mcpServers": { "mcs": { "command": program } } });
    serde_json::to_string_pretty(&servers).unwrap_or_default()
}
