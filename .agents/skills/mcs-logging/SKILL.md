---
name: mcs-logging
description: "Use when adding or changing a log line (log::error! … log::debug! in Rust, api.systemLogWrite in the UI), or changing the system log, the System Log panel or Report an issue."
---

# Logging

The system log (`src-tauri/src/syslog.rs`) keeps the last 2000 lines in memory (the System Log
panel) and in `%LOCALAPPDATA%\MCS\mcs.log`. Its readers are a user who hit a problem and the
developer reading their bug report. Report an issue (⚙ menu) attaches the last 100 lines to a public
GitHub issue.

## Never in a log line
Anything a user wouldn't post publicly: exact positions (home, vehicle, waypoints, the map
cursor; a 1° terrain square name like N47E008 is fine),
parameter values, mission contents, API keys and tokens, full tile-server URLs (they can carry
keys: name the server instead), the text of the user's files. Paths only when the path is the
problem. Report an issue tells the user to read the report, but don't rely on that.

## Levels
- `error`: something the user will notice broke (a pop-out didn't open, a panel crashed).
- `warn`: MCS recovered or fell back (tiles offline for a while, terrain paused, a default used).
- `info`: what happened, rarely: connect / disconnect, a file loaded, a download done, a fallback
  path taken (params over the list protocol instead of FTP).
- `debug` / `trace`: for developers, seen only with `MCS_LOG=debug`. Still not per packet.

## Never flood
2000 lines go in seconds at telemetry rate, and the useful line goes with them.
- Nothing per MAVLink message, telemetry frame, tile, render or timer tick.
- Log state changes, not states: "link lost" once, not every second while it is lost.
- A failure that repeats per item (a tile server that's down, a handler that panics on each
  message): `mcs_util::log_throttle::LogThrottle` (first now, then one per period with
  `skipped_note`). Panics are throttled per place in the panic hook.
- Retries: log the first failure and the outcome, not each attempt.

## Write it for the bug report
Say what failed, on what, and what MCS did next: `terrain N47E008 download failed, pausing
downloads: timeout`. Not `error: Err(Io(..))` alone. Start lower case, no trailing period, no
"MCS:" prefix (the target says where it came from).

## Where lines come from
- Rust: the `log` macros, in any crate. The target is the module; other crates are kept only at
  warn and up. Don't `println!` / `eprintln!` (a release build has no console).
- UI: only through `api.systemLogWrite(level, text)` (target `mcs::ui`), for errors: panel
  crashes (`PanelErrorBoundary`) and uncaught errors (App) already go there. Not for UI events;
  `console.*` is for development only.
- Vehicle STATUSTEXT, command acks and the user's own logic messages belong in Messages
  (`logMessage`), not here.
- Panics: `crash.log` and the system log, by the panic hook in `lib.rs`.
