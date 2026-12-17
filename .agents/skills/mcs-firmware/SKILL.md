---
name: mcs-firmware
description: "Use when changing firmware flashing: the mcs-firmware crate (.apj / .px4 files, the USB bootloader protocol, finding the bootloader's port, ArduPilot's firmware manifest, installing or updating a bootloader, STM32 DFU), VEHICLE > Install Firmware, the mcs-flash command-line tool, or the bin folder of command-line tools."
---

# Flashing flight controllers

One implementation, two front ends: `src-tauri/crates/mcs-firmware` does everything; the app
(`src-tauri/src/firmware.rs`, `src/vehicle/InstallFirmware.tsx`) and `mcs-flash` (arguments and
printing only) call it. Each protocol's sources are in the doc comment of `bootloader.rs` and
`dfu.rs`; take any change from them, never from memory (AGENTS.md).

## Firmware (rules tested in `tests/flash.rs`)
- Nothing is erased before every check passed: board id, fits the flash, bootloader protocol
  revision 3 to 5. No "force" option. Inconsistent files are refused (`apj.rs`).
- BOOT only after the board's CRC of the whole flash equals ours (`crc.rs`). Anything that stops
  it after the erase leaves the board in its bootloader; the message says to flash again.
- Probed (`find.rs`): a port named (mcs-flash), one that appears, or one whose USB product ends
  in `-BL`. Other ports are only listened to: the app restarts a disarmed autopilot heard there
  (`usb_autopilot`), never on a USB-serial bridge (a radio). A port list that can't be read is an
  error, never "no ports".
- External flash images (`extf_image`) are refused until implemented from the sources.
- A connected vehicle is restarted into its bootloader only when disarmed and on a serial link,
  through `Hub::take_over_link` (which also stops auto-reconnect taking the port).
- The fakes (`fake.rs`, `fake_dfu.rs`) behave as the devices do: a new fault gets a knob and a test.

## Bootloaders (tests: `tests/dfu.rs`, `calibration.rs`)
- A running ArduPilot updates its own: `SetupCommand::FlashBootloader` (MAV_CMD_FLASH_BOOTLOADER,
  param 5 = 290876). ArduPilot only, disarmed only.
- Installing one goes through the STM32 ROM's DFU mode (`dfu.rs`, ST's AN3156). That ROM can't be
  erased, so an install can always be redone. Never through the bootloader protocol.
- The file is checked before the chip is touched (no .hex / .apj, at most 128 KiB, a vector table
  for the start of flash). Only its pages are erased, each chunk addressed on its own, all of it
  read back and compared before the chip leaves DFU. Never mass erase, Read Unprotect or option
  bytes.
- `dfu-core` only parses descriptors (its download leaves DFU before a read-back); `nusb` is the
  transport and needs WinUSB on Windows (`dfu_usb.rs` names Zadig).

## Published firmware
`manifest.rs` reads ArduPilot's manifest (keys from its generator, cited there) for Install
Firmware and DroneCAN updates, and names bootloaders (`Tools/Bootloaders/<board>_bl.bin`).
Downloads are its `net` feature (`mcs-net`), on only for the app and `mcs-vehicle`. A download
comes before the vehicle is touched; a build's board id must equal the manifest's. The list is
read only while a "published" source is chosen. A release may be one stable version
(`FirmwareRelease::Version`, manifest `STABLE-x.y.z`).

## Command-line tools
`mcs-flash` never goes online (user decision): no `mcs-net`, not even through `mcs-firmware`
(`never_depends_on_the_network_crate` in `tests/cli.rs`). `scripts/build-tools.mjs` builds each
tool on its own (feature unification) into `src-tauri/bin-bundle/`, installed as
`<install folder>/bin` for PATH. A new tool joins `TOOLS` there and the notices' own-crate list
(`scripts/third-party-notices.mjs`). Exit codes are in `--help` and tested in `tests/cli.rs`.

## Tests
`cargo test -p mcs-firmware -p mcs-flash`; `firmware_commands_check_before_starting` in
`src-tauri/src/ipc_tests.rs`; `src/vehicle/InstallFirmware.test.tsx`. Never a real board
(`mcs-tests`).
