---
name: mcs-firmware
description: "Use when changing firmware flashing: the mcs-firmware crate (.apj / .px4 files, the USB bootloader protocol, finding the bootloader's port, ArduPilot's firmware manifest), VEHICLE > Install Firmware, the mcs-flash command-line tool, or the bin folder of command-line tools."
---

# Flashing flight controllers

One implementation, two front ends: `src-tauri/crates/mcs-firmware` does everything; the app
(`src-tauri/src/firmware.rs`, `src/vehicle/InstallFirmware.tsx`) and the `mcs-flash` tool
(`src-tauri/crates/mcs-flash`, arguments and printing only) call it. The protocol and its sources
are in the doc comment of `src-tauri/crates/mcs-firmware/src/bootloader.rs`; take any change to it
from the bootloader sources named there, never from memory (AGENTS.md).

## Rules that keep a board safe (each has a test in `src-tauri/crates/mcs-firmware/tests/flash.rs`)
- Nothing is erased before every check passed: board id equals the file's, the image fits the
  flash, a bootloader protocol revision MCS speaks (3 to 5). No "force" option.
- BOOT is sent only after the board's CRC of the whole flash equals ours (`crc.rs`: seed 0, no
  final XOR, padded with 0xFF to the flash size). A mismatch, an error, a cancel or a pulled
  cable after the erase leaves the board in its bootloader; the message says to flash again.
- A file is refused, not guessed at, when it is inconsistent (`apj.rs`).
- Only a port the user named, or one that appears during the wait, is ever probed (`find.rs`):
  a radio or GPS already plugged in never gets a byte.
- Never flash the bootloader itself; external flash images (`extf_image`) are refused until
  their protocol is implemented from the sources and tested.
- A connected vehicle is restarted into its bootloader only when disarmed and on a serial link;
  the restart goes through `Hub::take_over_link`, which also stops auto-reconnect taking the port.
- The fake bootloader (`fake.rs`) behaves as the device does (writes clear bits only, lead words
  held back until BOOT): a new fault gets a fake knob and a test there.

## Published firmware
`src-tauri/crates/mcs-firmware/src/manifest.rs` reads ArduPilot's manifest (key names from its
generator, cited there) for Install Firmware and DroneCAN node updates. Downloading is its `net`
feature (through `mcs-net`), on only for the app and `mcs-vehicle`. A published build is
downloaded before the vehicle is restarted (a failed download leaves the board untouched), and
its board id must equal the manifest's. The list is read only while "Published" is chosen.

## Command-line tools
`mcs-flash` never goes online (user decision): no `mcs-net`, not even through `mcs-firmware`
(`never_depends_on_the_network_crate` in its `tests/cli.rs`); `scripts/build-tools.mjs` builds each
tool on its own so another tool's features don't reach it.
`mcs-convert` and `mcs-flash` build into `src-tauri/bin-bundle/` (`scripts/build-tools.mjs`),
installed as `<install folder>/bin`, one folder for PATH; a new tool joins `TOOLS` in that
script and the notices' own-crate list (`scripts/third-party-notices.mjs`). Exit codes are in
each tool's `--help` and tested in its `tests/cli.rs`.

## Tests
Crate: `cargo test -p mcs-firmware -p mcs-flash`. Commands: `firmware_commands_check_before_starting`
in `src-tauri/src/ipc_tests.rs`. Page: `src/vehicle/InstallFirmware.test.tsx`. Real boards are
never used in tests (`mcs-tests`).
