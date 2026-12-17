//! Logic functions (SYSTEM > Logic Functions): the commands the UI uses to edit and drive them,
//! and the `logic` event they report through. They run in Rust (mcs-logic's runner, started in
//! setup), so a UI reload or a busy WebView doesn't stop them; the UI shows their state, carries
//! out what only it can (speech, sounds, screens, the plan), and answers their questions.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use mcs_logic::model::{LogicControl, LogicRule};
use mcs_logic::runner::{ActionOutcome, Logic, LogicOptions, LogicSnapshot, SwitchState};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::mission::Mission;
use tauri::{AppHandle, Runtime, State};

/// The running logic functions (managed state).
pub(crate) struct LogicApp(pub Arc<Logic>);

/// Where the functions are saved: `%LOCALAPPDATA%\MCS\logic.json`, or `MCS_LOGIC_FILE` (driving
/// MCS from a script, so the user's own functions are never touched).
pub(crate) fn store_path() -> Option<PathBuf> {
    if let Some(f) = std::env::var_os("MCS_LOGIC_FILE") {
        return Some(PathBuf::from(f));
    }
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("MCS").join("logic.json"))
}

/// Start the runner (its thread reads the file; nothing slow here).
pub(crate) fn start<R: Runtime>(app: &AppHandle<R>, hub: Arc<Hub>, mission_busy: Arc<AtomicBool>, store: Option<PathBuf>) -> LogicApp {
    let handle = app.clone();
    LogicApp(Arc::new(Logic::start(hub, LogicOptions { store, mission_busy }, move |e| {
        crate::emit_ui(&handle, e)
    })))
}

/// Functions, buttons / switches and their state (the UI's start, and after a reload).
#[tauri::command]
pub async fn logic_state(logic: State<'_, LogicApp>) -> Result<LogicSnapshot, String> {
    Ok(logic.0.snapshot())
}

/// Replace the functions (saved at once).
#[tauri::command]
pub async fn logic_set_rules(logic: State<'_, LogicApp>, rules: Vec<LogicRule>) -> Result<(), String> {
    logic.0.set_rules(rules)
}

/// Replace the buttons / switches (saved at once).
#[tauri::command]
pub async fn logic_set_controls(logic: State<'_, LogicApp>, controls: Vec<LogicControl>) -> Result<(), String> {
    logic.0.set_controls(controls)
}

/// A button pressed: logic functions see it, and its own actions run; returns what became of
/// each (waits for the vehicle's answers, off the async workers).
#[tauri::command]
pub async fn logic_press(logic: State<'_, LogicApp>, id: String) -> Result<Vec<ActionOutcome>, String> {
    let l = logic.0.clone();
    tauri::async_runtime::spawn_blocking(move || l.press(&id)).await.map_err(|e| e.to_string())
}

/// A switch turned: logic functions see it, and its "on" / "off" actions run when it changed.
#[tauri::command]
pub async fn logic_set_switch(logic: State<'_, LogicApp>, id: String, state: SwitchState) -> Result<Vec<ActionOutcome>, String> {
    let l = logic.0.clone();
    tauri::async_runtime::spawn_blocking(move || l.set_switch(&id, state))
        .await
        .map_err(|e| e.to_string())
}

/// The vehicle selected in the UI, which the functions watch (null: the first one).
#[tauri::command]
pub async fn logic_select_vehicle(logic: State<'_, LogicApp>, sysid: Option<u8>) -> Result<(), String> {
    logic.0.select_vehicle(sysid);
    Ok(())
}

/// Send / Don't send for an open question.
#[tauri::command]
pub async fn logic_answer(logic: State<'_, LogicApp>, id: u64, send: bool) -> Result<(), String> {
    logic.0.answer(id, send);
    Ok(())
}

/// The planned mission a "write the mission" action asked for (`needPlan`).
#[tauri::command]
pub async fn logic_plan_reply(logic: State<'_, LogicApp>, request: u64, mission: Option<Mission>) -> Result<(), String> {
    logic.0.plan_reply(request, mission);
    Ok(())
}

/// Pause the functions while a telemetry log plays (DATA > Log Playback; on by default), or let
/// them run on the recorded telemetry.
#[tauri::command]
pub async fn logic_set_hold_in_playback(logic: State<'_, LogicApp>, hold: bool) -> Result<(), String> {
    logic.0.set_hold_in_playback(hold);
    Ok(())
}
