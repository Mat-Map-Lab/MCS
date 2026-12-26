//! Installing a bootloader through an STM32 chip's own USB DFU mode: the boot loader in the chip's
//! ROM (USB 0483:DF11), entered by holding the board's BOOT button, or pulling BOOT0 high, while
//! it powers up. It is how a board with no bootloader, or a damaged one, gets ArduPilot's
//! (https://ardupilot.org/dev/docs/using-DFU-to-load-bootloader.html: the `_bl.bin` file, written
//! at 0x08000000). This ROM can't be erased, so a failed install can always be done again.
//!
//! The protocol is ST's DfuSe extension of USB DFU 1.1, from AN3156 ("USB DFU protocol used in
//! the STM32 bootloader"):
//! - Requests (Table 2): DNLOAD 1, UPLOAD 2, GETSTATUS 3, CLRSTATUS 4, ABORT 6. Each is a class
//!   request to the DFU interface.
//! - DNLOAD with wValue 0 carries a command: 0x21 + address sets the address pointer, and 0x41 +
//!   address erases one page. Mass erase (0x41 alone) and Read Unprotect (0x92) are never sent.
//! - DNLOAD with wValue >= 2 writes at `(wValue - 2) * length + pointer`, 2 to 2048 bytes.
//! - UPLOAD with wValue >= 2 reads the same way, from dfuIDLE or dfuUPLOAD-IDLE only.
//! - A DNLOAD runs at the next GETSTATUS, which answers dfuDNBUSY. The GETSTATUS after that says
//!   whether it worked: dfuDNLOAD-IDLE, or dfuERROR with errTARGET (bad address) or errVENDOR
//!   (read protection).
//! - A DNLOAD of 0 bytes leaves DFU and jumps to the pointer's reset vector (the pointer + 4).
//!
//! The install, in order:
//! 1. Check the file is a bootloader image based at the start of flash. Its first words must
//!    be an initial stack pointer in RAM and a reset handler inside the image.
//! 2. Bring the chip to dfuIDLE.
//! 3. Erase only the pages the image covers.
//! 4. Write it, setting the pointer before every chunk (so no address depends on the chunk
//!    size).
//! 5. Read all of it back and compare. The chip does no check of its own: AN3156 relies on
//!    USB's CRCs.
//! 6. Only if every byte matches, leave DFU at 0x08000000.
//!
//! The image is padded with 0xFF to a multiple of 32 bytes, as ArduPilot rounds its own
//! bootloader writes (AP_HAL_ChibiOS `Util::flash_bootloader`; an STM32H7 programs 32-byte flash
//! words). Option bytes are never touched.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub use dfu_core::{State, Status};

use crate::bootloader::{Failure, FlashStage};

/// The STM32 ROM boot loader's USB ids in DFU mode.
pub const ST_VID: u16 = 0x0483;
pub const DFU_PID: u16 = 0xDF11;
/// Where STM32 flash starts and ArduPilot's bootloader goes.
pub const FLASH_BASE: u32 = 0x0800_0000;
/// The largest file taken as a bootloader. ArduPilot's are tens of KiB (CubeOrange_bl.bin is
/// about 40 KiB); a firmware image is far larger and is refused rather than written here.
pub const MAX_BOOTLOADER: usize = 128 * 1024;
/// Most bytes per write or read (AN3156 5.1 and 4.1).
const MAX_CHUNK: usize = 2048;
/// Padding unit: ArduPilot's `(fw_size + 31U) & ~31U`.
const ALIGN: usize = 32;

const DFU_DNLOAD: u8 = 1;
const DFU_UPLOAD: u8 = 2;
const DFU_GETSTATUS: u8 = 3;
const DFU_CLRSTATUS: u8 = 4;
const DFU_ABORT: u8 = 6;
const CMD_SET_ADDRESS: u8 = 0x21;
const CMD_ERASE: u8 = 0x41;

/// How long one erase or write may keep the chip busy. A 128 KiB STM32H7 sector takes about
/// a second or two to erase; the chip says how long to wait between polls.
const BUSY_TIMEOUT: Duration = Duration::from_secs(30);
/// The longest wait between polls, whatever the chip asks.
const MAX_POLL: Duration = Duration::from_secs(1);

/// The DFU interface's class requests, on the real chip (see `dfu_usb`) or a fake in tests. Err:
/// the transfer failed (a stall, or the board is gone), in words.
pub trait Usb {
    fn control_in(&mut self, request: u8, value: u16, length: u16) -> Result<Vec<u8>, String>;
    fn control_out(&mut self, request: u8, value: u16, data: &[u8]) -> Result<(), String>;
}

/// The chip's internal flash, as its DFU interface describes it. An example string is
/// `@Internal Flash  /0x08000000/04*016Kg,01*064Kg,07*128Kg`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Where the flash starts.
    pub address: u32,
    /// Its erasable pages, in order, in bytes.
    pub pages: Vec<u32>,
    /// wTransferSize: most bytes per request.
    pub transfer_size: u16,
}

impl Target {
    /// Reads the first memory region of an interface string. That is the address, then the
    /// pages ([`page_sizes`]).
    pub fn parse(interface: &str, transfer_size: u16) -> Result<Target, String> {
        let bad = || format!("The chip described its flash in a way MCS does not understand ({interface:?}).");
        let mut parts = interface.split('/');
        let _name = parts.next();
        let address = parts
            .next()
            .and_then(|a| a.trim().strip_prefix("0x"))
            .and_then(|a| u32::from_str_radix(a, 16).ok())
            .ok_or_else(bad)?;
        let layout = parts.next().ok_or_else(bad)?;
        let pages = page_sizes(layout.trim()).ok_or_else(bad)?;
        if pages.is_empty() || transfer_size < 2 {
            return Err(bad());
        }
        Ok(Target { address, pages, transfer_size })
    }

    fn size(&self) -> u64 {
        self.pages.iter().map(|&p| u64::from(p)).sum()
    }

    /// The start of each page holding part of `[address, address + len)`.
    fn pages_for(&self, len: usize) -> Vec<u32> {
        let end = u64::from(self.address) + len as u64;
        let mut at = u64::from(self.address);
        let mut out = Vec::new();
        for &p in &self.pages {
            if at >= end {
                break;
            }
            out.push(at as u32);
            at += u64::from(p);
        }
        out
    }

    fn chunk(&self) -> usize {
        usize::from(self.transfer_size).min(MAX_CHUNK)
    }
}

/// Most pages a chip's flash may claim: several times any STM32's (2 MiB in 2 KiB pages is 1024).
const MAX_PAGES: usize = 8192;

/// The pages of a layout such as `04*016Kg,01*064Kg`: count*size, a multiplier (K, M or a space)
/// and a type letter. None if it makes no sense. Not dfu-core's parser: the string comes from the
/// device, and that one makes as many pages as it claims (up to 2^32 each) and panics on some.
fn page_sizes(layout: &str) -> Option<Vec<u32>> {
    let mut pages = Vec::new();
    for part in layout.split(',') {
        let (count, size) = part.split_once('*')?;
        let (size, suffix) = size.split_at_checked(size.len().checked_sub(2)?)?;
        let multiplier = match suffix.as_bytes().first()? {
            b'K' => 1024,
            b'M' => 1024 * 1024,
            b' ' => 1,
            _ => return None,
        };
        let size = size.parse::<u32>().ok()?.checked_mul(multiplier)?;
        let count = count.parse::<usize>().ok()?;
        if count > MAX_PAGES - pages.len() {
            return None;
        }
        pages.extend(std::iter::repeat_n(size, count));
    }
    Some(pages)
}

/// The image as written: padded with erased flash (0xFF) to a multiple of 32 bytes.
pub fn padded(image: &[u8]) -> Vec<u8> {
    let mut v = image.to_vec();
    v.resize(image.len().div_ceil(ALIGN) * ALIGN, 0xFF);
    v
}

/// Whether `image` looks like a bootloader for the start of flash. If it doesn't, says what it
/// looks like instead. The check uses the Cortex-M vector table the image must begin with.
pub fn check_image(image: &[u8]) -> Result<(), String> {
    if image.starts_with(b":") {
        return Err("This is an Intel HEX file; choose the bootloader's .bin file (e.g. CubeOrange_bl.bin).".into());
    }
    if image.starts_with(b"{") {
        return Err("This is a firmware file (.apj / .px4); a bootloader is the board's _bl.bin file.".into());
    }
    let Some(&[s0, s1, s2, s3, r0, r1, r2, r3]) = image.first_chunk() else {
        return Err("This file is too short to be a bootloader.".into());
    };
    if image.len() > MAX_BOOTLOADER {
        return Err(format!(
            "This file ({} KiB) is larger than any bootloader ({} KiB at most): it looks like a firmware image. Choose the board's _bl.bin file.",
            image.len() / 1024,
            MAX_BOOTLOADER / 1024
        ));
    }
    let (sp, reset) = (u32::from_le_bytes([s0, s1, s2, s3]), u32::from_le_bytes([r0, r1, r2, r3]));
    // Cortex-M: the initial stack pointer is word aligned and points into on-chip RAM (STM32
    // CCM at 0x1000_0000, SRAM / TCM / AXI RAM below 0x4000_0000).
    if sp % 4 != 0 || !(0x1000_0000..=0x4000_0000).contains(&sp) {
        return Err("This file does not start like an STM32 program (no stack pointer in RAM): it is not a bootloader .bin file.".into());
    }
    // The reset handler is a Thumb address (odd) inside this image, written at the start of
    // flash. A program built for elsewhere (firmware after a bootloader) fails this.
    let target = u64::from(reset & !1);
    let start = u64::from(FLASH_BASE);
    if reset & 1 == 0 || target < start || target >= start + image.len() as u64 {
        return Err(format!(
            "This file's start address (0x{reset:08x}) is not inside it at 0x{FLASH_BASE:08x}: it is not a bootloader for the start of flash."
        ));
    }
    Ok(())
}

/// One GETSTATUS answer.
#[derive(Debug, Clone, Copy)]
struct GetStatus {
    status: Status,
    poll: Duration,
    state: State,
}

/// What a DfuSe error status means for the user.
fn status_words(status: Status) -> String {
    match status {
        Status::ErrVendor => {
            "The chip's flash is read-protected (the ROM refuses to change it; MCS does not remove protection, which erases the whole chip)".into()
        }
        Status::ErrTarget => "The chip refused the address (this file or this chip is not what MCS expected)".into(),
        Status::ErrErase | Status::ErrCheckErased => "The chip could not erase its flash".into(),
        Status::ErrWrite | Status::ErrProg => "The chip could not write its flash".into(),
        other => format!("The chip reported an error ({other})"),
    }
}

struct Dfu<'a> {
    usb: &'a mut dyn Usb,
}

impl Dfu<'_> {
    fn get_status(&mut self) -> Result<GetStatus, String> {
        let b = self.usb.control_in(DFU_GETSTATUS, 0, 6)?;
        let Some(&[status, poll0, poll1, poll2, state, _]) = b.first_chunk() else {
            return Err(format!("The chip's status was too short ({} bytes)", b.len()));
        };
        let poll = u64::from(u32::from_le_bytes([poll0, poll1, poll2, 0]));
        Ok(GetStatus {
            status: Status::from(status),
            poll: Duration::from_millis(poll).min(MAX_POLL),
            state: State::from(state),
        })
    }

    /// To dfuIDLE, from an error (CLRSTATUS) or an upload or download in progress (ABORT).
    fn idle(&mut self) -> Result<(), String> {
        for _ in 0..3 {
            let s = self.get_status()?;
            match s.state {
                State::DfuIdle => return Ok(()),
                State::DfuError => self.usb.control_out(DFU_CLRSTATUS, 0, &[])?,
                _ => self.usb.control_out(DFU_ABORT, 0, &[])?,
            }
        }
        Err("The chip did not return to its idle state".into())
    }

    /// Runs the DNLOAD just sent: polls GETSTATUS while busy, until dfuDNLOAD-IDLE.
    fn finish(&mut self) -> Result<(), String> {
        let start = Instant::now();
        loop {
            let s = self.get_status()?;
            match s.state {
                State::DfuDnbusy | State::DfuDnloadSync => {
                    if start.elapsed() > BUSY_TIMEOUT {
                        return Err("The chip stayed busy too long".into());
                    }
                    std::thread::sleep(s.poll);
                }
                State::DfuDnloadIdle if s.status == Status::Ok => return Ok(()),
                State::DfuError => {
                    let _ = self.usb.control_out(DFU_CLRSTATUS, 0, &[]);
                    return Err(status_words(s.status));
                }
                other => return Err(format!("The chip went to an unexpected state ({other})")),
            }
        }
    }

    fn command(&mut self, code: u8, address: u32) -> Result<(), String> {
        let mut b = [code, 0, 0, 0, 0];
        b[1..].copy_from_slice(&address.to_le_bytes());
        self.usb.control_out(DFU_DNLOAD, 0, &b)?;
        self.finish()
    }

    fn write(&mut self, address: u32, data: &[u8]) -> Result<(), String> {
        self.command(CMD_SET_ADDRESS, address)?;
        self.usb.control_out(DFU_DNLOAD, 2, data)?;
        self.finish()
    }

    fn read(&mut self, address: u32, len: usize) -> Result<Vec<u8>, String> {
        // Set Address is a download, and an upload starts only from idle.
        self.idle()?;
        self.command(CMD_SET_ADDRESS, address)?;
        self.usb.control_out(DFU_ABORT, 0, &[])?;
        let b = self.usb.control_in(DFU_UPLOAD, 2, len as u16)?;
        if b.len() != len {
            return Err(format!("The chip sent {} bytes of {len}", b.len()));
        }
        Ok(b)
    }

    /// Leaves DFU and starts what is at `address`.
    fn leave(&mut self, address: u32) -> Result<(), String> {
        self.idle()?;
        self.command(CMD_SET_ADDRESS, address)?;
        self.usb.control_out(DFU_DNLOAD, 2, &[])?;
        match self.get_status() {
            Ok(s) if s.state == State::DfuManifest || s.state == State::DfuManifestSync => Ok(()),
            Ok(s) => Err(format!("The chip did not leave DFU mode ({}, {})", s.state, s.status)),
            // It may already have disconnected to start the bootloader.
            Err(_) => Ok(()),
        }
    }
}

fn failure(stage: FlashStage, erased: bool, why: impl std::fmt::Display) -> Failure {
    let state = if stage == FlashStage::Boot {
        "The bootloader was written and checked; if the board does not start it, unplug it and plug it in again (without holding BOOT)."
    } else if erased && stage == FlashStage::Erase {
        "The bootloader area may have been erased, but the chip's DFU mode is built in and is not affected: put the board in DFU mode again and install it again."
    } else if erased {
        "The bootloader area was erased, but the chip's DFU mode is built in and is not affected: put the board in DFU mode again and install it again."
    } else {
        "Nothing was written: the board is as it was."
    };
    Failure {
        stage,
        erased,
        message: format!("{why}. {state}"),
    }
}

/// Installs the bootloader `image` at the start of flash through the chip's DFU mode on `usb`,
/// described by `target`. The steps: check, idle, erase its pages, write, read back and compare,
/// leave DFU. `progress` gets (stage, done, total) in bytes while writing and reading back.
/// `cancel` is honored until the comparison; after the erase, a cancel leaves the board in DFU
/// mode without a bootloader.
pub fn install(usb: &mut dyn Usb, target: &Target, image: &[u8], cancel: &AtomicBool, progress: &mut dyn FnMut(FlashStage, u64, u64)) -> Result<(), Failure> {
    use FlashStage::*;
    progress(Identify, 0, 0);
    check_image(image).map_err(|e| failure(Identify, false, e.trim_end_matches('.')))?;
    if target.address != FLASH_BASE {
        return Err(failure(
            Identify,
            false,
            format!(
                "This chip's flash starts at 0x{:08x}, not 0x{FLASH_BASE:08x}: it is not an STM32 MCS knows",
                target.address
            ),
        ));
    }
    let data = padded(image);
    if data.len() as u64 > target.size() {
        return Err(failure(Identify, false, "The bootloader is larger than the chip's flash"));
    }
    let mut dfu = Dfu { usb };
    dfu.idle().map_err(|e| failure(Identify, false, e))?;
    let cancelled = |stage, erased| failure(stage, erased, "Cancelled");
    if cancel.load(Ordering::Relaxed) {
        return Err(cancelled(Identify, false));
    }

    progress(Erase, 0, 0);
    for (i, page) in target.pages_for(data.len()).into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            // Before the first page's erase, nothing has changed.
            return Err(cancelled(Erase, i > 0));
        }
        dfu.command(CMD_ERASE, page)
            .map_err(|e| failure(Erase, true, format!("{e} (page 0x{page:08x})")))?;
    }

    let total = data.len() as u64;
    let chunk = target.chunk();
    progress(Program, 0, total);
    for (i, part) in data.chunks(chunk).enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(cancelled(Program, true));
        }
        let at = (i * chunk) as u64;
        dfu.write(FLASH_BASE + at as u32, part)
            .map_err(|e| failure(Program, true, format!("{e} at byte {at}")))?;
        progress(Program, at + part.len() as u64, total);
    }

    progress(Verify, 0, total);
    for (i, part) in data.chunks(chunk).enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(cancelled(Verify, true));
        }
        let at = i * chunk;
        let got = dfu
            .read(FLASH_BASE + at as u32, part.len())
            .map_err(|e| failure(Verify, true, format!("{e} reading back byte {at}")))?;
        if let Some(j) = got.iter().zip(part).position(|(a, b)| a != b) {
            return Err(failure(Verify, true, format!("The chip's flash does not match the file at byte {}", at + j)));
        }
        progress(Verify, (at + part.len()) as u64, total);
    }

    progress(Boot, 0, 0);
    dfu.leave(FLASH_BASE).map_err(|e| failure(Boot, true, e))?;
    log::info!(
        "firmware: bootloader of {} bytes written at 0x{FLASH_BASE:08x} through DFU, read back and matched",
        image.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_chip_flash_layout() {
        let t = Target::parse("@Internal Flash  /0x08000000/04*016Kg,01*064Kg,07*128Kg", 2048).unwrap();
        assert_eq!(t.address, FLASH_BASE);
        assert_eq!(t.pages.len(), 12);
        assert_eq!(t.pages[0], 16 * 1024);
        assert_eq!(t.pages[4], 64 * 1024);
        assert_eq!(t.size(), 1024 * 1024);
        // A 40 KiB bootloader covers three 16 KiB pages.
        assert_eq!(t.pages_for(40 * 1024), vec![0x0800_0000, 0x0800_4000, 0x0800_8000]);
        let h7 = Target::parse("@Internal Flash   /0x08000000/16*128Kg", 1024).unwrap();
        assert_eq!(h7.pages_for(40_204), vec![0x0800_0000]);
        assert!(Target::parse("@Option Bytes  /0x5200201C/01*128 e", 2048).is_ok());
        assert!(Target::parse("nonsense", 2048).is_err());
        assert!(Target::parse("@Internal Flash  /08000000/04*016Kg", 2048).is_err());
        // What a hostile device could claim: refused, without making the pages.
        for layout in [
            "4294967295*001Kg",
            "8192*001Kg,01*001Kg",
            "01*4294967295Mg",
            "01*K",
            "01*1\u{20ac}",
            "01*016\u{e9}g",
            "",
        ] {
            assert!(Target::parse(&format!("@Internal Flash /0x08000000/{layout}"), 2048).is_err(), "{layout}");
        }
    }

    #[test]
    fn pads_to_32_bytes() {
        assert_eq!(padded(&[1; 33]).len(), 64);
        assert_eq!(padded(&[1; 64]).len(), 64);
        assert_eq!(padded(&[1; 33])[33..], [0xFF; 31]);
    }

    #[test]
    fn tells_a_bootloader_from_other_files() {
        let mut bl = vec![0u8; 1024];
        bl[..4].copy_from_slice(&0x2002_0000u32.to_le_bytes());
        bl[4..8].copy_from_slice(&0x0800_0101u32.to_le_bytes());
        assert!(check_image(&bl).is_ok());
        assert!(check_image(b":020000040800F2\n").unwrap_err().contains("HEX"));
        assert!(check_image(br#"{"board_id": 9}"#).unwrap_err().contains(".apj"));
        assert!(check_image(&vec![0u8; MAX_BOOTLOADER + 1]).unwrap_err().contains("larger"));
        // Built for after a bootloader (reset handler beyond this image).
        let mut app = bl.clone();
        app[4..8].copy_from_slice(&0x0800_8101u32.to_le_bytes());
        assert!(check_image(&app).unwrap_err().contains("start address"));
        // Not Thumb, and no stack in RAM.
        let mut even = bl.clone();
        even[4..8].copy_from_slice(&0x0800_0100u32.to_le_bytes());
        assert!(check_image(&even).is_err());
        let mut nosp = bl.clone();
        nosp[..4].copy_from_slice(&0x0800_0000u32.to_le_bytes());
        assert!(check_image(&nosp).unwrap_err().contains("stack"));
    }
}
