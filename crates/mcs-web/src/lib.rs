//! MCS web: the web planner's Rust side. The GitHub Pages site runs the PLAN screen in a browser
//! (`npm run build:web`, `src/web/`), where the Tauri commands that need no vehicle and no PC are
//! answered by this crate compiled to WebAssembly (`scripts/build-wasm.mjs`). It is the web
//! counterpart of `src-tauri/src/plan.rs`: same crate (mcs-mission), same results.
//!
//! The interface is plain WebAssembly (no wasm-bindgen): the page copies the command name and
//! its input into memory from [`mcs_alloc`], calls [`mcs_call`], copies the JSON answer
//! (`{"ok": …}` or `{"err": "…"}`) from [`mcs_answer`] and frees its inputs with [`mcs_free`].

use mcs_mission::missionfile::{self, ExportFormat, PlanFile};
use mcs_mission::qgcplan::QgcVehicle;
use mcs_mission::{Mission, kml, mission_commands, wpfile};
use serde::Serialize;

/// Answer `command` for `input` (each command says what its input is): JSON, `{"ok": value}` or
/// `{"err": "readable message"}`.
pub fn call(command: &str, input: &[u8]) -> String {
    let result = match command {
        // input: nothing. ok: Catalog.
        "mission_catalog" => json(&mission_commands::catalog()),
        // input: a .waypoints file. ok: Mission.
        "wpfile_parse" => wpfile::parse(&String::from_utf8_lossy(input)).and_then(|m| json(&m)),
        // input: Mission (JSON). ok: the .waypoints file's text.
        "wpfile_write" => serde_json::from_slice::<Mission>(input)
            .map_err(|e| format!("not a mission: {e}"))
            .and_then(|m| json(&wpfile::write(&m))),
        // input: {"plan": PlanFile, "format": ExportFormat, "name": "…", "vehicle": QgcVehicle}.
        // ok: {"text": the file, "warnings": [what the format couldn't hold]}.
        "plan_export" => serde_json::from_slice::<ExportInput>(input)
            .map_err(|e| format!("not an export: {e}"))
            .and_then(|x| {
                let (text, warnings) = missionfile::export(&x.plan, x.format, &x.name, x.vehicle);
                json(&serde_json::json!({ "text": text, "warnings": warnings }))
            }),
        // input: a .mission or .waypoints file. ok: LoadedFile.
        "plan_load" => missionfile::parse_any(&String::from_utf8_lossy(input)).and_then(|f| json(&f)),
        // input: a .mission file. ok: PlanFile.
        "missionfile_parse" => missionfile::parse(&String::from_utf8_lossy(input)).and_then(|p| json(&p)),
        // input: PlanFile (JSON). ok: the .mission file's text.
        "missionfile_write" => serde_json::from_slice::<PlanFile>(input)
            .map_err(|e| format!("not a plan: {e}"))
            .and_then(|p| json(&missionfile::write(&p, "MCS web planner"))),
        // input: a .kml or .kmz file. ok: Shape[].
        "kml_parse" => kml::parse_bytes(input).and_then(|s| json(&s)),
        _ => Err(format!("unknown command {command}")),
    };
    match result {
        Ok(v) => format!("{{\"ok\":{v}}}"),
        Err(e) => format!("{{\"err\":{}}}", serde_json::Value::String(e)),
    }
}

/// What `plan_export` takes.
#[derive(serde::Deserialize)]
struct ExportInput {
    plan: PlanFile,
    format: ExportFormat,
    name: String,
    vehicle: QgcVehicle,
}

fn json(v: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(v).map_err(|e| e.to_string())
}

/// `len` bytes for the page to fill (a command name, an input). Never null: 1 byte for 0.
#[unsafe(no_mangle)]
pub extern "C" fn mcs_alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

/// Frees what [`mcs_alloc`] gave (`len` as asked for).
///
/// # Safety
/// `ptr` and `len` must come from one [`mcs_alloc`], freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mcs_free(ptr: *mut u8, len: usize) {
    // SAFETY: the caller passes back a buffer made by mcs_alloc with this capacity.
    drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
}

thread_local! {
    /// The last answer of [`mcs_call`], until the next call (the page copies it out first).
    static ANSWER: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// [`call`] across the WebAssembly boundary: returns the answer's length; [`mcs_answer`] is
/// where it is, valid until the next call. A panic answers `{"err": …}` instead of trapping, so
/// one bad file never breaks the page.
///
/// # Safety
/// Each (ptr, len) must be memory from [`mcs_alloc`] holding `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mcs_call(cmd: *const u8, cmd_len: usize, input: *const u8, input_len: usize) -> usize {
    // SAFETY: the caller gives memory it filled, of these lengths.
    let (cmd, input) = unsafe { (std::slice::from_raw_parts(cmd, cmd_len), std::slice::from_raw_parts(input, input_len)) };
    let answer = std::panic::catch_unwind(|| call(&String::from_utf8_lossy(cmd), input))
        .unwrap_or_else(|_| "{\"err\":\"internal error (the file may be damaged)\"}".to_string());
    let len = answer.len();
    ANSWER.with(|a| *a.borrow_mut() = answer.into_bytes());
    len
}

/// Where the last answer of [`mcs_call`] is.
#[unsafe(no_mangle)]
pub extern "C" fn mcs_answer() -> *const u8 {
    ANSWER.with(|a| a.borrow().as_ptr())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(command: &str, input: &[u8]) -> serde_json::Value {
        let v: serde_json::Value = serde_json::from_str(&call(command, input)).unwrap();
        v.get("ok").unwrap_or_else(|| panic!("{command}: {v}")).clone()
    }

    #[test]
    fn answers_like_the_desktop_commands() {
        let catalog = ok("mission_catalog", b"");
        assert!(catalog["commands"].as_array().unwrap().len() > 10);
        assert_eq!(catalog, serde_json::to_value(mission_commands::catalog()).unwrap());

        let text = "QGC WPL 110\r\n0\t1\t0\t16\t0\t0\t0\t0\t-35.3632621\t149.1652374\t584.090000\t1\r\n\
                    1\t0\t3\t16\t0.00000000\t0.00000000\t0.00000000\t0.00000000\t-35.35900000\t149.16400000\t100.000000\t1\r\n";
        let mission = ok("wpfile_parse", text.as_bytes());
        assert_eq!(mission["items"].as_array().unwrap().len(), 1);
        assert_eq!(ok("wpfile_write", mission.to_string().as_bytes()), text);

        // Ground stations as a plan without any has them: a file read back has them so.
        let gcs = serde_json::to_value(missionfile::GroundStations::default()).unwrap();
        let plan =
            serde_json::json!({ "name": "web", "notes": "", "home": null, "mission": [], "fence": [], "rally": [], "surveys": [], "overlays": [], "gcs": gcs });
        let file = ok("missionfile_write", plan.to_string().as_bytes());
        assert!(file.as_str().unwrap().contains("\"generator\": \"MCS web planner\""));
        assert_eq!(ok("missionfile_parse", file.as_str().unwrap().as_bytes()), plan);
        assert_eq!(
            ok("plan_load", file.as_str().unwrap().as_bytes()),
            serde_json::json!({ "kind": "plan", "plan": plan })
        );
        assert_eq!(ok("plan_load", text.as_bytes())["kind"], "waypoints");
        let x = serde_json::json!({ "plan": plan, "format": "qgc", "name": "web", "vehicle": { "family": "copter", "px4": true } });
        let out = ok("plan_export", x.to_string().as_bytes());
        assert!(out["text"].as_str().unwrap().contains("\"fileType\": \"Plan\""));
        assert_eq!(out["warnings"].as_array().unwrap().len(), 1); // the empty mission
        assert_eq!(ok("plan_load", out["text"].as_str().unwrap().as_bytes())["kind"], "qgc");
    }

    #[test]
    fn errors_are_readable_text() {
        let v: serde_json::Value = serde_json::from_str(&call("wpfile_parse", b"hello")).unwrap();
        assert!(v["err"].as_str().unwrap().contains("not a .waypoints file"));
        let v: serde_json::Value = serde_json::from_str(&call("nope", b"")).unwrap();
        assert!(v["err"].as_str().is_some());
    }

    #[test]
    fn the_wasm_interface_round_trips() {
        let send = |s: &[u8]| {
            let p = mcs_alloc(s.len());
            unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), p, s.len()) };
            p
        };
        let (cmd, input) = (b"wpfile_parse".as_slice(), b"QGC WPL 110\n".as_slice());
        let (c, i) = (send(cmd), send(input));
        let len = unsafe { mcs_call(c, cmd.len(), i, input.len()) };
        let answer = unsafe { std::str::from_utf8(std::slice::from_raw_parts(mcs_answer(), len)).unwrap().to_string() };
        assert_eq!(answer, r#"{"ok":{"home":null,"items":[]}}"#);
        unsafe {
            mcs_free(c, cmd.len());
            mcs_free(i, input.len());
        }
    }
}
