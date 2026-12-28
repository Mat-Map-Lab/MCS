---
name: mcs-firmware
description: "Use when changing firmware flashing: the mcs-firmware crate (.apj / .px4 files, the USB bootloader protocol, finding the bootloader's port, ArduPilot's firmware manifest, installing or updating a bootloader, STM32 DFU), VEHICLE > Install Firmware, the mcs-flash command-line tool, or the bin folder of command-line tools."
---

# Flashing flight controllers

One implementation, two front ends: `crates/mcs-firmware` does everything; the app
(`crates/ui/mcs-setup/src/setup/firmware.rs` the page, `crates/ui/mcs-setup/src/setup/flash.rs` its work) and `mcs-flash` (arguments and
printing only) call it. Each protocol's sources are in the doc comment of `bootloader.rs` and
`dfu.rs`; take any change from them, never from memory.

## Firmware (tested in `crates/mcs-firmware/tests/flash.rs`)
- Nothing is erased before every check passed: board id, fits the flash, bootloader protocol
  revision 3 to 5. No "force" option. Inconsistent files are refused (`apj.rs`).
- BOOT only after the board's CRC of the whole flash equals ours (`crc.rs`). Anything that stops
  it after the erase leaves the board in its bootloader; the message says to flash again.
- Probed (`find.rs`): a port named (mcs-flash), one that appears, or one whose USB product ends
  in `-BL`. Other ports are only listened to: the app restarts a disarmed autopilot heard there
  (`usb_autopilot`), never on a USB-serial bridge (a radio). A port list that can't be read is an
  error, never "no ports".
- External flash images (`extf_image`) are refused until implemented from the sources.
- A connected vehicle is restarted into its bootloader only when disarmed and over the board's own USB
  port, never a USB-serial adapter (`usb_port_check`). `Hub::take_over_link_if` checks again just before
  the restart, and stops auto-reconnect taking the port.
- The page looks at no port or USB device before the user confirmed. All it reaches goes through
  `Outside` (`crates/ui/mcs-setup/src/setup/flash.rs`), so that tests can't touch hardware.

## Bootloaders (tested in `crates/mcs-firmware/tests/dfu.rs`)
- A running ArduPilot updates its own: `SetupCommand::FlashBootloader` (MAV_CMD_FLASH_BOOTLOADER,
  param 5 = 290876). ArduPilot only, disarmed only.
- Installing one goes through the STM32 ROM's DFU mode (`dfu.rs`, ST's AN3156). That ROM can't be
  erased, so an install can always be redone. Never through the bootloader protocol.
- The file is checked before the chip is touched (no .hex / .apj, at most 128 KiB, a vector table
  for the start of flash). Only its pages are erased, all of it read back and compared before the
  chip leaves DFU. Never mass erase, Read Unprotect or option bytes.

## Published firmware
`manifest.rs` reads ArduPilot's manifest for Install Firmware and DroneCAN updates. Downloads are the
`net` feature (`mcs-net`). A download comes before the vehicle is touched; a build's board id must
equal the manifest's.

## Command-line tools
`mcs-flash` never goes online (user decision): `never_depends_on_the_network_crate` in
`crates/mcs-flash/tests/cli.rs`. `scripts/build-tools.mjs` builds each tool on its own into
`packaging/bin-bundle/`, installed as `<install folder>/bin`. A new tool joins `TOOLS` there.
Exit codes are in `--help` and tested.

## Tests
`cargo test -p mcs-firmware -p mcs-flash`; the page: `cargo test -p mcs-setup -- flash firmware`.
**Never a real board.** The page's flashing has not been tried on hardware yet.
