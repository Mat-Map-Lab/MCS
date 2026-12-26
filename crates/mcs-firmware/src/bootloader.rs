//! The flight controller's USB bootloader protocol, and the update ([`flash`]).
//!
//! Sources: PX4-Bootloader `bl.c` (BSD-3-Clause) and ArduPilot's
//! `Tools/AP_Bootloader/bl_protocol.cpp` (the device side), ArduPilot's
//! `Tools/scripts/uploader.py` (BSD-3-Clause, the host side). Every command ends with EOC, and the
//! bootloader answers INSYNC followed by OK, FAILED or INVALID (an unknown command gets no answer).
//!
//! The update, in order: sync; ask the bootloader's protocol revision (3 to 5 accepted; revision
//! 2's verify commands exist in no current bootloader), board id, board revision and flash size;
//! check the file fits the board; erase (the bootloader checks the flash reads back blank);
//! program in 252-byte chunks, each answered; ask the CRC of the whole flash and compare it with
//! the file's; only then BOOT. Nothing is written before every check has passed. The bootloader
//! keeps the image's first words in RAM until BOOT and will not start an image without them, so
//! an update that stops part way leaves the board in its bootloader, ready to be flashed again.
//!
//! Not supported yet: boards whose firmware has an external flash image (`extf_image`). The
//! bootloader itself is never written through this protocol: see [`crate::dfu`] (the chip's own
//! DFU mode, which can't be erased) and the autopilot's own update (MAV_CMD_FLASH_BOOTLOADER).

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
pub use serialport::SerialPort;

use crate::apj::Apj;
use crate::crc;

// Replies.
const INSYNC: u8 = 0x12;
const EOC: u8 = 0x20;
const OK: u8 = 0x10;
const FAILED: u8 = 0x11;
const INVALID: u8 = 0x13;
const BAD_SILICON_REV: u8 = 0x14;
// Commands.
const GET_SYNC: u8 = 0x21;
const GET_DEVICE: u8 = 0x22;
const CHIP_ERASE: u8 = 0x23;
const PROG_MULTI: u8 = 0x27;
const GET_CRC: u8 = 0x29;
/// Leave the bootloader and start the firmware (uploader.py calls it REBOOT).
const BOOT: u8 = 0x30;
// GET_DEVICE arguments.
const INFO_BL_REV: u8 = 1;
const INFO_BOARD_ID: u8 = 2;
const INFO_BOARD_REV: u8 = 3;
const INFO_FLASH_SIZE: u8 = 4;
/// ArduPilot's bootloader only; PX4's answers INVALID.
const INFO_EXTF_SIZE: u8 = 6;

/// Bootloader protocol revisions this host speaks.
pub const BL_REV_MIN: u32 = 3;
pub const BL_REV_MAX: u32 = 5;
/// Bytes per PROG_MULTI: a multiple of 4 that fits the bootloaders' 256-byte buffer and the
/// one-byte length (uploader.py's PROG_MULTI_MAX).
pub const PROG_CHUNK: usize = 252;
/// The bootloader's baud rate on its serial port (USB ignores it).
pub const BAUD: u32 = 115_200;

/// A reply to an ordinary command (uploader.py's port timeout).
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);
/// The erase answers only when done, after checking the flash is blank. uploader.py waits 20 s;
/// a little more costs nothing, since a board whose erase stopped is still in its bootloader.
const ERASE_TIMEOUT: Duration = Duration::from_secs(30);
/// The CRC is computed over the whole flash before the answer.
const CRC_TIMEOUT: Duration = Duration::from_secs(10);

/// A connection to a bootloader: a serial port, or a fake in tests.
pub trait Port: Read + Write + Send {
    /// How long a read waits for the first byte, and a write for room.
    fn set_timeout(&mut self, timeout: Duration) -> io::Result<()>;
    /// Drops anything received and not yet read.
    fn clear_input(&mut self) -> io::Result<()>;
}

impl Port for Box<dyn serialport::SerialPort> {
    fn set_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        serialport::SerialPort::set_timeout(self.as_mut(), timeout).map_err(io::Error::from)
    }
    fn clear_input(&mut self) -> io::Result<()> {
        self.clear(serialport::ClearBuffer::Input).map_err(io::Error::from)
    }
}

/// Opens a serial port for the bootloader.
pub fn open(name: &str) -> Result<Box<dyn serialport::SerialPort>, String> {
    serialport::new(name, BAUD).timeout(REPLY_TIMEOUT).open().map_err(|e| format!("{name}: {e}"))
}

/// What the bootloader says about its board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardInfo {
    /// Bootloader protocol revision.
    pub bl_rev: u32,
    pub board_id: u32,
    pub board_rev: u32,
    /// Bytes of flash the firmware may use.
    pub flash_size: u32,
    /// Bytes of external flash (0 if none, or a bootloader that cannot say).
    pub extf_size: u32,
}

/// A step of the update (the app shows its own `FlashPhase`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashStage {
    /// Finding the bootloader and reading what board it is.
    Identify,
    Erase,
    Program,
    /// Comparing the board's CRC of its flash with the file's.
    Verify,
    /// Starting the new firmware.
    Boot,
}

/// Why a command failed.
#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// No answer in time.
    Timeout,
    /// The port closed (the board unplugged or reset).
    Disconnected,
    /// An answer that is not INSYNC followed by a status.
    OutOfSync(u8),
    /// The bootloader answered FAILED.
    Failed,
    /// The bootloader answered INVALID (a command out of order or with a bad argument).
    Invalid,
    /// A chip revision with a flash erratum (uploader.py's message: check the chip's errata).
    BadSiliconRev,
    /// A bootloader protocol revision this host does not speak.
    Unsupported(u32),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            // WriteZero: Windows ends a write that timed out with no bytes taken, and no error.
            io::ErrorKind::TimedOut | io::ErrorKind::WriteZero => Error::Timeout,
            io::ErrorKind::BrokenPipe | io::ErrorKind::NotConnected | io::ErrorKind::ConnectionAborted | io::ErrorKind::UnexpectedEof => Error::Disconnected,
            _ => Error::Io(e),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Timeout => write!(f, "the bootloader did not answer"),
            Error::Disconnected => write!(f, "the board was disconnected"),
            Error::OutOfSync(b) => write!(f, "the bootloader's answer made no sense (0x{b:02x})"),
            Error::Failed => write!(f, "the bootloader reported a failure"),
            Error::Invalid => write!(f, "the bootloader refused the command"),
            Error::BadSiliconRev => write!(f, "this board's chip revision has a flash erratum; the bootloader refuses to flash it"),
            Error::Unsupported(rev) => write!(
                f,
                "bootloader protocol revision {rev} is not supported (MCS speaks {BL_REV_MIN} to {BL_REV_MAX})"
            ),
        }
    }
}

/// A session with a bootloader.
pub struct Bootloader<'a> {
    port: &'a mut dyn Port,
}

impl<'a> Bootloader<'a> {
    pub fn new(port: &'a mut dyn Port) -> Self {
        Bootloader { port }
    }

    /// Never flushes: that waits, with no timeout, until the board has taken every byte (tcdrain,
    /// FlushFileBuffers), so a board that stopped reading would block the update and its cancel.
    /// The port doesn't buffer; a write that stalls ends at the timeout, and lost bytes show as
    /// an answer that never comes.
    fn send(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.port.set_timeout(REPLY_TIMEOUT)?;
        self.port.write_all(bytes)?;
        Ok(())
    }

    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> Result<(), Error> {
        self.port.set_timeout(timeout)?;
        let mut left = buf;
        while !left.is_empty() {
            match self.port.read(left) {
                Ok(0) => return Err(Error::Disconnected),
                Ok(n) => {
                    let after = std::mem::take(&mut left).get_mut(n..);
                    left = after.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    /// INSYNC, then the status.
    fn get_sync(&mut self, timeout: Duration) -> Result<(), Error> {
        let mut b = [0u8; 2];
        self.recv(&mut b, timeout)?;
        if b[0] != INSYNC {
            return Err(Error::OutOfSync(b[0]));
        }
        match b[1] {
            OK => Ok(()),
            FAILED => Err(Error::Failed),
            INVALID => Err(Error::Invalid),
            BAD_SILICON_REV => Err(Error::BadSiliconRev),
            other => Err(Error::OutOfSync(other)),
        }
    }

    /// Drops anything pending and checks the bootloader answers.
    pub fn sync(&mut self) -> Result<(), Error> {
        self.sync_within(REPLY_TIMEOUT)
    }

    /// [`sync`](Self::sync), waiting at most `timeout` for the answer.
    pub fn sync_within(&mut self, timeout: Duration) -> Result<(), Error> {
        self.port.clear_input()?;
        self.send(&[GET_SYNC, EOC])?;
        self.get_sync(timeout)
    }

    /// GET_DEVICE: a 32-bit little-endian value, then INSYNC OK. A bootloader that does not know
    /// the argument answers only INSYNC INVALID, so the 4-byte read times out.
    fn info(&mut self, param: u8) -> Result<u32, Error> {
        self.send(&[GET_DEVICE, param, EOC])?;
        let mut v = [0u8; 4];
        self.recv(&mut v, REPLY_TIMEOUT)?;
        self.get_sync(REPLY_TIMEOUT)?;
        Ok(u32::from_le_bytes(v))
    }

    /// Syncs and reads what board this is. The bootloader allows an erase only after this.
    pub fn identify(&mut self) -> Result<BoardInfo, Error> {
        self.sync()?;
        let bl_rev = self.info(INFO_BL_REV)?;
        if !(BL_REV_MIN..=BL_REV_MAX).contains(&bl_rev) {
            return Err(Error::Unsupported(bl_rev));
        }
        // PX4's bootloader has no external flash: it refuses the question, so sync again.
        let extf_size = match self.info(INFO_EXTF_SIZE) {
            Ok(n) => n,
            Err(_) => {
                self.sync()?;
                0
            }
        };
        let board_id = self.info(INFO_BOARD_ID)?;
        let board_rev = self.info(INFO_BOARD_REV)?;
        let flash_size = self.info(INFO_FLASH_SIZE)?;
        Ok(BoardInfo {
            bl_rev,
            board_id,
            board_rev,
            flash_size,
            extf_size,
        })
    }

    /// Erases the firmware area; answers when the flash reads back blank.
    pub fn erase(&mut self) -> Result<(), Error> {
        self.send(&[CHIP_ERASE, EOC])?;
        self.get_sync(ERASE_TIMEOUT)
    }

    /// Writes the next chunk (a multiple of 4 bytes, at most [`PROG_CHUNK`]).
    pub fn program(&mut self, chunk: &[u8]) -> Result<(), Error> {
        debug_assert!(chunk.len() % 4 == 0 && chunk.len() <= PROG_CHUNK);
        let mut msg = Vec::with_capacity(chunk.len() + 3);
        msg.extend_from_slice(&[PROG_MULTI, chunk.len() as u8]);
        msg.extend_from_slice(chunk);
        msg.push(EOC);
        self.send(&msg)?;
        self.get_sync(REPLY_TIMEOUT)
    }

    /// The bootloader's CRC of its whole firmware area ([`crc::flash_crc`]).
    pub fn crc(&mut self) -> Result<u32, Error> {
        self.send(&[GET_CRC, EOC])?;
        let mut v = [0u8; 4];
        self.recv(&mut v, CRC_TIMEOUT)?;
        self.get_sync(REPLY_TIMEOUT)?;
        Ok(u32::from_le_bytes(v))
    }

    /// Writes the held-back first words and starts the firmware.
    pub fn boot(&mut self) -> Result<(), Error> {
        self.send(&[BOOT, EOC])?;
        self.get_sync(REPLY_TIMEOUT)
    }
}

/// The image as written: padded with erased flash (0xFF) to a multiple of 4 bytes. (uploader.py
/// pads with `bytes(0xFF)`, which is 255 zero bytes, not 0xFF; erased flash is what belongs there.)
pub fn padded_image(image: &[u8]) -> Vec<u8> {
    let mut v = image.to_vec();
    while v.len() % 4 != 0 {
        v.push(0xFF);
    }
    v
}

/// Whether `apj` may be written to the board the bootloader described; the reason if not.
pub fn check_fit(apj: &Apj, board: &BoardInfo) -> Result<(), String> {
    if apj.board_id != board.board_id {
        let name = apj.summary.as_deref().map(|s| format!(" ({s})")).unwrap_or_default();
        return Err(format!(
            "This firmware is for board id {}{name}; the connected board's id is {}.",
            apj.board_id, board.board_id
        ));
    }
    if apj.extf_image.is_some() {
        return Err("This firmware has an image for the board's external flash; MCS cannot flash those yet.".into());
    }
    // The first word is the application's vector (its stack pointer): erased flash there is no
    // firmware the bootloader can start, though its CRC would match after the erase.
    if apj.image.first_chunk().is_none_or(|word| *word == [0xFF; 4]) {
        return Err("This firmware's image does not start with a program (its first word is empty).".into());
    }
    let size = padded_image(&apj.image).len();
    if size as u64 > board.flash_size as u64 {
        return Err(format!(
            "This firmware ({size} bytes) is larger than the board's flash ({} bytes).",
            board.flash_size
        ));
    }
    Ok(())
}

/// Why an update stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub stage: FlashStage,
    /// Whether the old firmware is gone, or may be (the erase was sent and not refused): the board
    /// stays in its bootloader until it is flashed.
    pub erased: bool,
    /// Why, and what state the board is in, for the user.
    pub message: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

fn failure(stage: FlashStage, erased: bool, why: impl std::fmt::Display) -> Failure {
    let state = if stage == FlashStage::Boot {
        "The firmware was written and checked, but the board did not confirm it started; if it does not start, flash it again."
    } else if erased && stage == FlashStage::Erase {
        "The erase was not confirmed, so the board's old firmware may be gone: flash it again."
    } else if erased {
        "The board's old firmware was erased and it stays in its bootloader (it cannot start a partial image): flash it again."
    } else {
        "Nothing was written: the board still has its old firmware."
    };
    Failure {
        stage,
        erased,
        message: format!("{why}. {state}"),
    }
}

/// Flashes `apj` through the bootloader on `port`: identify, check the file fits, erase, program,
/// compare CRCs, boot. `progress` gets (stage, done, total) with done / total in bytes while
/// programming. `cancel` is honored up to the CRC check; once the erase has begun, a cancel
/// leaves the board in its bootloader. Returns what the bootloader said about the board.
pub fn flash(port: &mut dyn Port, apj: &Apj, cancel: &AtomicBool, progress: &mut dyn FnMut(FlashStage, u64, u64)) -> Result<BoardInfo, Failure> {
    use FlashStage::*;
    let mut bl = Bootloader::new(port);
    progress(Identify, 0, 0);
    let board = bl.identify().map_err(|e| failure(Identify, false, e))?;
    log::info!(
        "firmware: bootloader rev {}, board id {} rev {}, flash {} bytes",
        board.bl_rev,
        board.board_id,
        board.board_rev,
        board.flash_size
    );
    check_fit(apj, &board).map_err(|e| failure(Identify, false, e.trim_end_matches('.')))?;
    let image = padded_image(&apj.image);
    let expected = crc::flash_crc(&image, board.flash_size as usize);
    let cancelled = |stage, erased| failure(stage, erased, "Cancelled");
    if cancel.load(Ordering::Relaxed) {
        return Err(cancelled(Identify, false));
    }

    progress(Erase, 0, 0);
    // Again: the last moment a cancel leaves the old firmware.
    if cancel.load(Ordering::Relaxed) {
        return Err(cancelled(Erase, false));
    }
    // INVALID is the bootloader refusing the command before it erases anything (bl_protocol.cpp);
    // after any other error the erase may have begun.
    bl.erase().map_err(|e| failure(Erase, !matches!(e, Error::Invalid), e))?;

    let total = image.len() as u64;
    let mut done = 0u64;
    progress(Program, 0, total);
    for chunk in image.chunks(PROG_CHUNK) {
        if cancel.load(Ordering::Relaxed) {
            return Err(cancelled(Program, true));
        }
        bl.program(chunk).map_err(|e| failure(Program, true, format!("{e} at byte {done}")))?;
        done += chunk.len() as u64;
        progress(Program, done, total);
    }

    progress(Verify, 0, 0);
    let got = bl.crc().map_err(|e| failure(Verify, true, e))?;
    if got != expected {
        return Err(failure(
            Verify,
            true,
            format!("The board's flash does not match the file (CRC 0x{got:08x}, expected 0x{expected:08x})"),
        ));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(cancelled(Verify, true));
    }

    progress(Boot, 0, 0);
    bl.boot().map_err(|e| failure(Boot, true, e))?;
    log::info!("firmware: {} bytes written and verified (CRC 0x{expected:08x}), board started", image.len());
    Ok(board)
}
