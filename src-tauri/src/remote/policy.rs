//! What a browser on the web endpoint may run (SETTINGS > GCS Relay > Web browser), per command.
//! The rule matches the relay's endpoints: **Monitor** sends nothing to the vehicle (here: only
//! commands that read what MCS already knows), **Control** runs what MCS's own window runs. What
//! changes MCS on this PC (its settings, the relay, plugins, the network) is never run from a
//! browser, whatever the access: the user at the PC decides those.
//!
//! Every command in `generate_handler!` has a line here: `every_command_has_a_rule` fails the
//! build for one without. A command that isn't listed is refused, so a forgotten one fails closed.

use mcs_vehicle::relay::RelayAccess;
use serde_json::Value;

/// What a command needs from the browser's endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Reads what MCS knows (or works on the browser's own files): Monitor may.
    Watch,
    /// Sends to the vehicle, or changes what MCS is doing with it: Control only.
    Control,
    /// A read of the vehicle: Control asks the vehicle; Monitor gets what MCS already knows (as a
    /// Monitor relay endpoint is answered: the vehicle is never asked), see `server::read`.
    Read,
    /// Changes MCS on this PC (settings, relay, plugins, network, its window): never from a browser.
    Host,
    /// About MCS's own window (the cursor, startup timing): answered without running.
    Skip,
}

/// The rule for `cmd` (as the UI names it: `arm`, `plugin:app|version`); None: not known.
pub fn need(cmd: &str) -> Option<Need> {
    use Need::*;
    Some(match cmd {
        // The link and the vehicle.
        "list_ports" | "link_status" | "get_modes" | "modes_for" | "mavlink_inspector" | "named_values" | "watch_sources" | "link_stats" => Watch,
        "connect"
        | "disconnect"
        | "stop_reconnecting"
        | "arm"
        | "set_mode"
        | "rtl"
        | "set_mission_current"
        | "run_prearm_checks"
        | "send_command"
        | "setup_command"
        | "link_stats_reset" => Control,
        // Live graphs (a rate asked of the vehicle: Control only; Monitor's is dropped).
        "graph_samples" => Read,
        // Files: only in the browser's own folder (paths below).
        "text_file_read" | "text_file_write" => Watch,
        // Maps and terrain: what MCS has; lookups download through the network gate as usual.
        "map_cache_dir" | "chart_status" | "loop_status" | "tile_policy" => Watch,
        "set_map_online" | "set_commercial_tiles" | "set_custom_tile_servers" | "set_data_dir" | "set_terrain_settings" | "set_terrain_memory" => Host,
        "terrain_elevations" | "terrain_at" | "terrain_range" | "terrain_range_around" | "antenna_los" => Watch,
        // Online services: the PC's own.
        "net_status" | "net_overview" => Watch,
        "net_set_state" | "net_set_group" | "net_set_mirror" | "net_answer" | "net_pending_asks" => Host,
        // SETTINGS > General and GCS Relay: the PC's own.
        "set_keep_awake" | "set_auto_reconnect" | "set_gcs_sysid" | "relay_configure" | "relay_status" | "relay_kick" => Host,
        "move_cursor_by" | "startup_report" | "logic_select_vehicle" => Skip,
        "open_devtools" => Host,
        // MCS's own pop-out windows (a browser's are the browser's).
        "set_popout_on_top" | "resize_popout" | "popout_window" => Host,
        // Install Firmware: the boards on this PC's USB ports, its files and downloads.
        "firmware_file_info"
        | "firmware_builds"
        | "firmware_versions"
        | "firmware_flash"
        | "firmware_state"
        | "firmware_cancel"
        | "firmware_dfu_devices"
        | "firmware_install_bootloader" => Host,
        // RTK / GPS Inject: this PC's serial ports, its caster account.
        "rtk_connect" | "rtk_disconnect" | "rtk_set_inject" | "rtk_status" | "rtk_survey_in" | "rtk_use_position" | "ntrip_mountpoints" => Host,
        // The vehicle's onboard logs go into this PC's logs folder, for its REVIEW.
        "vehicle_logs" | "vehicle_log_download" | "vehicle_logs_cancel" => Host,
        // Parameters.
        "param_read" => Read,
        "params_download" | "param_set" | "params_commit" => Control,
        "param_meta" | "param_docs_catalog" | "param_docs_export" | "params_load_file" | "params_save_file" => Watch,
        "param_docs_download" | "param_docs_import" | "param_docs_remove" => Host,
        // DroneCAN: its session talks to the bus.
        "dronecan_state" | "dronecan_inspector" | "dronecan_stats" | "dronecan_message_types" => Watch,
        "dronecan_connect"
        | "dronecan_disconnect"
        | "dronecan_inspect"
        | "dronecan_set_filter"
        | "dronecan_params_read"
        | "dronecan_params_cancel"
        | "dronecan_param_set"
        | "dronecan_param_opcode"
        | "dronecan_restart"
        | "dronecan_update"
        | "dronecan_update_cancel"
        | "dronecan_find_update"
        | "dronecan_check_updates" => Control,
        // A passthrough opens a TCP port on this PC.
        "dronecan_passthrough_start" | "dronecan_passthrough_stop" => Host,
        // MAVFTP: every operation talks to the vehicle.
        "ftp_list" | "ftp_download" | "ftp_upload" | "ftp_read_text" | "ftp_remove" | "ftp_create_dir" | "ftp_rename" | "ftp_crc" | "ftp_cancel" => Control,
        // PLAN: files are the browser's; the kept plan is kept by the browser (never reaches here).
        "mission_catalog" | "kml_load_file" | "plan_load_file" | "plan_save_file" | "plan_export" | "mission_save_file" | "plan_files_existing" => Watch,
        "mission_download" => Read,
        "mission_upload" | "change_altitude" | "fly_to" => Control,
        "plan_restore" | "plan_startup_file" | "plan_autosave" | "plan_keep_aside" => Host,
        // SIMULATE.
        "sitl_status" | "sitl_frames" | "startup_screen" => Watch,
        "sitl_start" | "sitl_stop" => Control,
        // The system log and Report an issue.
        "system_log" | "system_log_write" | "debug_info" => Watch,
        // Logic functions: their state is shown; running them is control; their setup is the PC's.
        "logic_state" => Watch,
        "logic_press" | "logic_set_switch" | "logic_answer" | "logic_plan_reply" => Control,
        "logic_set_rules" | "logic_set_controls" | "logic_set_hold_in_playback" => Host,
        // The joystick is the PC's (the gamepad plugged into it): shown, set up and turned on there.
        "joystick_preset" | "joystick_state" => Watch,
        "joystick_set_config" | "joystick_start" | "joystick_stop" => Host,
        // Plugins: shown and run; installed and set up on the PC.
        "plugins_list" | "plugin_services" => Watch,
        "plugin_run"
        | "plugin_cancel"
        | "plugin_page_command"
        | "plugin_service_start"
        | "plugin_service_stop"
        | "plugins_mission"
        | "plugin_page_to_service"
        | "plugin_marker_moved" => Control,
        "plugins_folder"
        | "plugin_add"
        | "plugin_remove"
        | "plugin_set_enabled"
        | "plugin_set_values"
        | "plugin_set_granted"
        | "plugin_set_autostart"
        | "plugin_set_send_without_asking"
        | "plugin_set_send_without_asking_armed" => Host,
        // Telemetry logs: playback is shared (everyone sees the log played); recording is the PC's.
        "tlog_state" => Watch,
        "tlog_set_playing" | "tlog_seek" | "tlog_set_speed" => Control,
        // tlog_play: loads the log REVIEW opened, by its path on this PC.
        "set_tlog_recording" | "tlog_play" => Host,
        // REVIEW: one open log, the PC's (a browser's would mix with it): on the PC only.
        "review_open"
        | "review_close"
        | "review_series"
        | "review_fit"
        | "review_param_docs"
        | "review_link_tlog"
        | "review_field_docs"
        | "review_startup_file"
        | "review_find_tlogs" => Host,
        // Tauri's own: the version for About. Dialogs, events and links are the browser's.
        "plugin:app|version" | "plugin:app|name" | "plugin:app|tauri_version" => Watch,
        _ => return None,
    })
}

/// Why `cmd` is refused for `access`, or None when it may run.
pub fn refusal(cmd: &str, access: RelayAccess) -> Option<String> {
    match (need(cmd), access) {
        (None, _) => Some(format!("{cmd} can't be run from a web browser")),
        (Some(Need::Host), _) => Some("that is set on the MCS PC itself, not from a web browser".into()),
        (Some(Need::Control), RelayAccess::Monitor) => Some("this browser may only watch (SETTINGS > GCS Relay on the MCS PC gives it full control)".into()),
        _ => None,
    }
}

/// Why `args` can't be given from a browser, even with control: a program to run on the PC is
/// the PC's to choose (a SITL build of the user's own, or arguments that could name its files).
pub fn refused_args(cmd: &str, args: &Value) -> Option<String> {
    let set = |p: &str| args.pointer(p).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty());
    (cmd == "sitl_start" && (set("/options/customBinary") || set("/options/extraArgs")))
        .then(|| "a SITL program of your own, and extra arguments, are set on the MCS PC itself".into())
}

/// Commands that write a file (in a browser's folder, `path_args`), and the argument naming it:
/// one at a time per browser, refused once its folder is full, and undone when the file takes
/// it over the limit (`MAX_SESSION_FILES`).
pub fn written_file(cmd: &str) -> Option<&'static str> {
    match cmd {
        "plan_save_file" | "plan_export" | "mission_save_file" | "params_save_file" | "text_file_write" => Some("path"),
        "ftp_download" => Some("dest"),
        _ => None,
    }
}

/// Commands that never show what came from the link: the ones a browser may still run while a
/// telemetry log plays back (it isn't shared). `link_status` is answered without the log.
pub fn without_the_link(cmd: &str) -> bool {
    WITHOUT_THE_LINK.contains(&cmd)
}

const WITHOUT_THE_LINK: &[&str] = &[
    "list_ports",
    "watch_sources",
    "text_file_read",
    "text_file_write",
    "map_cache_dir",
    "chart_status",
    "loop_status",
    "tile_policy",
    "terrain_elevations",
    "terrain_at",
    "terrain_range",
    "terrain_range_around",
    "antenna_los",
    "net_status",
    "net_overview",
    "param_meta",
    "param_docs_catalog",
    "param_docs_export",
    "params_load_file",
    "params_save_file",
    "mission_catalog",
    "kml_load_file",
    "plan_load_file",
    "plan_save_file",
    "plan_export",
    "mission_save_file",
    "plan_files_existing",
    "sitl_frames",
    "startup_screen",
    "plugins_list",
    "joystick_preset",
];

/// The arguments of `cmd` that name files on this PC: a browser may only name its own folder's
/// (what it uploaded, and what it saves before downloading).
pub fn path_args(cmd: &str) -> &'static [&'static str] {
    match cmd {
        "text_file_read" | "text_file_write" | "kml_load_file" | "plan_load_file" | "plan_save_file" | "plan_export" | "mission_save_file"
        | "params_load_file" | "params_save_file" | "review_open" | "review_link_tlog" | "dronecan_update" => &["path"],
        "plan_files_existing" => &["paths"],
        "ftp_download" => &["dest", "within"],
        "ftp_upload" => &["source"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The commands `generate_handler!` lists in lib.rs, by the names the UI calls them.
    fn registered() -> Vec<String> {
        let lib = include_str!("../lib.rs");
        let start = lib.find("generate_handler![").expect("lib.rs registers its commands") + "generate_handler![".len();
        let end = start + lib[start..].find("])").unwrap();
        lib[start..end]
            .lines()
            .map(|l| l.split("//").next().unwrap())
            .flat_map(|l| l.split(','))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.rsplit("::").next().unwrap().to_string())
            .collect()
    }

    #[test]
    fn every_command_has_a_rule() {
        let commands = registered();
        assert!(commands.len() > 100, "found {} commands", commands.len());
        let missing: Vec<_> = commands.iter().filter(|c| need(c).is_none()).collect();
        assert!(missing.is_empty(), "say what a web browser may do with these (remote/policy.rs): {missing:?}");
    }

    #[test]
    fn monitor_watches_and_control_commands() {
        assert_eq!(refusal("link_status", RelayAccess::Monitor), None);
        assert!(refusal("arm", RelayAccess::Monitor).unwrap().contains("only watch"));
        assert_eq!(refusal("arm", RelayAccess::Control), None);
        // Reads: never refused (Monitor's are answered from what MCS knows).
        for cmd in ["param_read", "mission_download", "graph_samples"] {
            assert_eq!(need(cmd), Some(Need::Read), "{cmd}");
            assert_eq!(refusal(cmd, RelayAccess::Monitor), None, "{cmd}");
        }
        for host in ["relay_configure", "set_data_dir", "plugin_add", "net_set_state", "open_devtools"] {
            assert!(refusal(host, RelayAccess::Control).unwrap().contains("MCS PC"), "{host}");
        }
        assert!(refusal("plugin:dialog|open", RelayAccess::Control).is_some());
        assert!(refusal("no_such_command", RelayAccess::Control).is_some());
    }

    /// A command a browser may run that takes a file on this PC confines it: every argument
    /// named like a path (in the generated contract) is in `path_args`, unless it is a path on the
    /// vehicle (MAVFTP).
    #[test]
    fn every_file_argument_is_confined() {
        let contract = include_str!("../../../src/core/generated/commands.ts");
        let pathlike = |a: &str| ["path", "paths", "dest", "source", "within", "dir", "file", "files", "folder"].contains(&a);
        let on_vehicle = |cmd: &str, a: &str| cmd.starts_with("ftp_") && a == "path";
        let mut wrong = Vec::new();
        for line in contract.lines() {
            let Some((cmd, rest)) = line.trim().split_once(": { args: {") else { continue };
            let args = rest.split('}').next().unwrap();
            if !matches!(need(cmd), Some(Need::Watch | Need::Control | Need::Read)) {
                continue;
            }
            for (arg, ty) in args
                .split(';')
                .filter_map(|a| a.split_once(':'))
                .map(|(a, t)| (a.trim().trim_end_matches('?'), t.trim()))
            {
                // Files are named by strings (a type such as LoopSource isn't one).
                let text = ty.starts_with("string") || ty.starts_with("Array<string>");
                if text && pathlike(arg) && !on_vehicle(cmd, arg) && !path_args(cmd).contains(&arg) {
                    wrong.push(format!("{cmd}.{arg}"));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "confine these to the browser's folder (path_args), or make the command Host: {wrong:?}"
        );
    }

    #[test]
    fn file_commands_name_their_path_arguments() {
        for cmd in [
            "plan_load_file",
            "plan_save_file",
            "text_file_write",
            "ftp_download",
            "ftp_upload",
            "review_open",
        ] {
            assert!(!path_args(cmd).is_empty(), "{cmd}");
        }
    }

    #[test]
    fn a_browser_never_picks_a_program_for_the_pc_to_run() {
        let sitl = |custom: Value, extra: &str| serde_json::json!({ "options": { "vehicle": "plane", "customBinary": custom, "extraArgs": extra } });
        assert_eq!(
            refused_args("sitl_start", &sitl(Value::Null, "")),
            None,
            "the downloaded SITL: fine with control"
        );
        assert!(refused_args("sitl_start", &sitl("C:\\tmp\\x.exe".into(), "")).is_some());
        assert!(refused_args("sitl_start", &sitl(Value::Null, "--defaults C:\\secret.parm")).is_some());
        assert_eq!(refused_args("arm", &serde_json::json!({})), None);
    }

    /// What runs during playback is a command MCS has (no typo), and one Monitor may run.
    #[test]
    fn playback_lists_only_known_commands() {
        let all = registered();
        for cmd in WITHOUT_THE_LINK {
            assert!(all.iter().any(|c| c == cmd), "{cmd} isn't a command");
            assert_eq!(need(cmd), Some(Need::Watch), "{cmd}");
        }
    }
}
