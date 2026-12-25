---
name: mcs-logging
description: "Use when adding or changing a log line (log::error! … log::debug!), or changing the system log or the System Log panel."
---

# Logging

The system log (`src/debug/syslog.rs`) keeps the last 2000 lines in memory (the System Log panel) and in
`%LOCALAPPDATA%\MCS\mcs.log` (`MCS_NATIVE_LOG` for trial runs). A thread writes the file, so logging
never waits for the disk. Its readers are a user who hit a problem and the developer reading their
public bug report.

## Never in a log line
Anything a user wouldn't post publicly: exact positions (home, vehicle, waypoints, the map cursor; a
1° terrain square's name like N47E008 is fine), parameter values, mission contents, keys, passwords
and tokens, full tile-server URLs (they can carry keys: name the server), the text of the user's
files. Paths only when the path is the problem.

## Levels
- `error`: something the user will notice broke (a panel panicked, the window couldn't open).
- `warn`: MCS recovered or fell back (terrain paused, settings unreadable and kept aside).
- `info`: what happened, rarely: connect / disconnect, a file loaded, a fallback path taken.
- `debug` / `trace`: for developers, seen only with `MCS_LOG=debug`. Still not per packet.

## Never flood
2000 lines go in seconds at telemetry rate, and the useful line goes with them.
- Nothing per MAVLink message, frame, tile or timer tick. The UI is drawn up to hundreds of times a
  second: a log line in a `ui` function needs a change to report.
- Log changes, not states: "link lost" once, not every second while it is lost.
- A failure that repeats per item: `mcs_util::log_throttle::LogThrottle` (first now, then one per
  period with `skipped_note`). Panics are throttled per place in the panic hook.
- Retries: the first failure and the outcome, not each attempt.

## Write it for the bug report
Say what failed, on what, and what MCS did next: `terrain N47E008 download failed, pausing downloads:
timeout`. Not `error: Err(Io(..))` alone. Start lower case, no trailing period, no "MCS:" prefix (the
target says where it came from).

## Where lines come from
- The `log` macros, in any crate. Other people's crates are kept only at warn and up. No `println!` /
  `eprintln!`: a release build has no console of its own.
- Panics of every thread, by the panic hook (`log_panics`), flushed at once.
- What the vehicle said, and answers to commands, belong in Messages (`Inbox::say`,
  `crates/ui/mcs-pages/src/messages.rs`); what came of the user's click is a toast (`mcs-ui-controls`). Not here.
