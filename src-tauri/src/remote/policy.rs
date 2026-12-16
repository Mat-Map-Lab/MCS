//! What a browser on the web endpoint may run (SYSTEM > GCS Relay > Web browser), per command.
//! The rule matches the relay's endpoints: **Monitor** sends nothing to the vehicle (here: only
//! commands that read what MCS already knows), **Control** runs what MCS's own window runs. What
//! changes MCS on this PC (its settings, the relay, plugins, the network) is never run from a
//! browser, whatever the access: the user at the PC decides those.
//!
//! Every command in `generate_handler!` has a line here: `every_command_has_a_rule` fails the
//! build for one without. A command that isn't listed is refused, so a forgotten one fails closed.

use mcs_vehicle::relay::RelayAccess;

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
        "list_ports" | "link_status" | "get_modes" | "modes_for" | "mavlink_inspector" | "named_values" | "watch_sources" => Watch,
        "connect" | "disconnect" | "stop_reconnecting" | "arm" | "set_mode" | "rtl" | "set_mission_current" | "run_prearm_checks" | "send_command"
        | "setup_command" => Control,
        // Live graphs (a rate asked of the vehicle: Control only; Monitor's is dropped).
        "graph_samples" => Read,
        // Files: only in the browser's own folder (paths below).
        "text_file_read" | "text_file_write" => Watch,
        // Maps and terrain: what MCS has; lookups download through the network gate as usual.
        "map_cache_dir" | "chart_status" | "loop_status" | "tile_policy" => Watch,
        "set_map_online" | "set_commercial_tiles" | "set_custom_tile_servers" | "set_data_dir" | "set_terrain_settings" => Host,
        "terrain_elevations" | "terrain_at" | "terrain_range" | "terrain_range_around" => Watch,
        // Online services: the PC's own.
        "net_status" | "net_overview" => Watch,
        "net_set_state" | "net_set_group" | "net_set_mirror" | "net_answer" | "net_pending_asks" => Host,
        // SYSTEM > Settings and GCS Relay: the PC's own.
        "set_keep_awake" | "set_auto_reconnect" | "set_gcs_sysid" | "relay_configure" | "relay_status" | "relay_kick" => Host,
        "move_cursor_by" | "startup_report" | "logic_select_vehicle" => Skip,
        "open_devtools" => Host,
        // Parameters.
        "param_read" => Read,
        "params_download" | "param_set" | "params_commit" => Control,
        "param_meta" | "param_docs_catalog" | "param_docs_export" | "params_load_file" | "params_save_file" => Watch,
        "param_docs_download" | "param_docs_import" | "param_docs_remove" => Host,
        // DroneCAN: its session talks to the bus.
        "dronecan_state" | "dronecan_inspector" | "dronecan_stats" | "dronecan_message_types" => Watch,
        "dronecan_connect" | "dronecan_disconnect" | "dronecan_inspect" | "dronecan_set_filter" | "dronecan_params_read" | "dronecan_params_cancel"
        | "dronecan_param_set" | "dronecan_param_opcode" | "dronecan_restart" | "dronecan_update" | "dronecan_update_cancel" | "dronecan_find_update"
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
        // SIMULATION.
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
        "plugin_run" | "plugin_cancel" | "plugin_page_command" | "plugin_service_start" | "plugin_service_stop" | "plugins_mission" | "plugin_page_to_service"
        | "plugin_marker_moved" => Control,
        "plugins_folder" | "plugin_add" | "plugin_remove" | "plugin_set_enabled" | "plugin_set_values" | "plugin_set_granted" | "plugin_set_autostart"
        | "plugin_set_send_without_asking" | "plugin_set_send_without_asking_armed" => Host,
        // Telemetry logs: playback is shared (everyone sees the log played); recording is the PC's.
        "tlog_state" => Watch,
        "tlog_set_playing" | "tlog_seek" | "tlog_set_speed" => Control,
        "set_tlog_recording" => Host,
        // LOG REVIEW: a log the browser sent.
        "review_open" | "review_close" | "review_series" | "review_fit" | "review_param_docs" | "review_link_tlog" | "review_field_docs" => Watch,
        "review_startup_file" | "review_find_tlogs" => Host,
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
        (Some(Need::Control), RelayAccess::Monitor) => {
            Some("this browser may only watch (SYSTEM > GCS Relay on the MCS PC gives it full control)".into())
        }
        _ => None,
    }
}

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
            for (arg, ty) in args.split(';').filter_map(|a| a.split_once(':')).map(|(a, t)| (a.trim().trim_end_matches('?'), t.trim())) {
                // Files are named by strings (a type such as LoopSource isn't one).
                let text = ty.starts_with("string") || ty.starts_with("Array<string>");
                if text && pathlike(arg) && !on_vehicle(cmd, arg) && !path_args(cmd).contains(&arg) {
                    wrong.push(format!("{cmd}.{arg}"));
                }
            }
        }
        assert!(wrong.is_empty(), "confine these to the browser's folder (path_args), or make the command Host: {wrong:?}");
    }

    #[test]
    fn file_commands_name_their_path_arguments() {
        for cmd in ["plan_load_file", "plan_save_file", "text_file_write", "ftp_download", "ftp_upload", "review_open"] {
            assert!(!path_args(cmd).is_empty(), "{cmd}");
        }
    }
}
