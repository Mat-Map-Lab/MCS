//! A bootloader in memory, for tests: behaves as ArduPilot's (`Tools/AP_Bootloader/bl_protocol.cpp`)
//! and PX4's (`bl.c`) do on the device. Erase only after sync and GET_DEVICE. Writes can only clear
//! bits, as on real flash, so writing without an erase shows in the CRC. The first 32 bytes are
//! held back until BOOT, and the CRC is computed over them. BOOT starts the firmware only if those
//! words are there. It can be made to fail: erase failure, a flipped bit, an unplugged cable.

use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use crate::bootloader::Port;
use crate::crc;

const LEAD: usize = 32;

pub struct FakeBootloader {
    pub bl_rev: u32,
    pub board_id: u32,
    pub board_rev: u32,
    pub flash_size: u32,
    /// None: a bootloader without external flash support (PX4's), which refuses the question.
    pub extf_size: Option<u32>,
    pub flash: Vec<u8>,
    /// The held-back first bytes, once written.
    lead: Option<[u8; LEAD]>,
    address: usize,
    synced: bool,
    device_asked: bool,
    pub erased: bool,
    /// BOOT received with a complete image: the new firmware runs.
    pub booted: bool,
    /// Command bytes received, in order.
    pub commands: Vec<u8>,
    /// Faults.
    pub fail_erase: bool,
    /// The erase command gets no answer (the port failed around it).
    pub silent_erase: bool,
    /// The erase command is refused.
    pub refuse_erase: bool,
    /// Flip a bit at this address before reporting the CRC (a word that read back wrong).
    pub flip_bit_at: Option<usize>,
    /// The cable comes out when this many chunks have been written.
    pub disconnect_after_chunks: Option<usize>,
    chunks: usize,
    disconnected: bool,
    input: Vec<u8>,
    output: VecDeque<u8>,
}

impl FakeBootloader {
    /// A board with old firmware in its flash.
    pub fn new(board_id: u32, flash_size: u32) -> Self {
        FakeBootloader {
            bl_rev: 5,
            board_id,
            board_rev: 0,
            flash_size,
            extf_size: Some(0),
            flash: (0..flash_size).map(|i| (i * 13 + 7) as u8).collect(),
            lead: None,
            address: 0,
            synced: false,
            device_asked: false,
            erased: false,
            booted: false,
            commands: Vec::new(),
            fail_erase: false,
            silent_erase: false,
            refuse_erase: false,
            flip_bit_at: None,
            disconnect_after_chunks: None,
            chunks: 0,
            disconnected: false,
            input: Vec::new(),
            output: VecDeque::new(),
        }
    }

    /// Whether the board would start its firmware now (no blank first word).
    pub fn bootable(&self) -> bool {
        !self.flash.starts_with(&[0xFF; 4])
    }

    fn reply(&mut self, status: u8) {
        self.output.extend([0x12, status]);
    }

    /// Handles one command if it has all arrived; false if more bytes are needed.
    fn step(&mut self) -> bool {
        let Some(&cmd) = self.input.first() else { return false };
        let need = match cmd {
            0x22 => 3,
            0x27 => match self.input.get(1) {
                Some(&n) => n as usize + 3,
                None => return false,
            },
            0x21 | 0x23 | 0x29 | 0x30 => 2,
            _ => 1,
        };
        if self.input.len() < need {
            return false;
        }
        let msg: Vec<u8> = self.input.drain(..need).collect();
        self.commands.push(cmd);
        let eoc_ok = msg.last() == Some(&0x20);
        match cmd {
            _ if need > 1 && !eoc_ok => self.reply(0x13),
            0x21 => {
                self.synced = true;
                self.reply(0x10);
            }
            0x22 => {
                let v = match msg.get(1).copied().unwrap_or_default() {
                    1 => Some(self.bl_rev),
                    2 => Some(self.board_id),
                    3 => Some(self.board_rev),
                    4 => Some(self.flash_size),
                    6 => self.extf_size,
                    _ => None,
                };
                match v {
                    Some(v) => {
                        self.device_asked = true;
                        self.output.extend(v.to_le_bytes());
                        self.reply(0x10);
                    }
                    None => self.reply(0x13),
                }
            }
            0x23 => {
                if self.silent_erase {
                    return true;
                }
                if self.refuse_erase || !(self.synced && self.device_asked) {
                    self.reply(0x13);
                } else if self.fail_erase {
                    let half = self.flash.len() / 2;
                    self.flash.iter_mut().take(half).for_each(|b| *b = 0xFF);
                    self.erased = true;
                    self.reply(0x11);
                } else {
                    self.flash.fill(0xFF);
                    self.lead = None;
                    self.address = 0;
                    self.erased = true;
                    self.reply(0x10);
                }
            }
            0x27 => {
                let data = msg.get(2..msg.len() - 1).unwrap_or_default();
                if data.len() % 4 != 0 || self.address + data.len() > self.flash.len() {
                    self.reply(0x13);
                    return true;
                }
                if self.disconnect_after_chunks == Some(self.chunks) {
                    self.disconnected = true;
                    return true;
                }
                for (i, &b) in data.iter().enumerate() {
                    let a = self.address + i;
                    if let Some(lead) = self.lead.get_or_insert([0xFF; LEAD]).get_mut(a) {
                        *lead = b;
                    } else if let Some(flash) = self.flash.get_mut(a) {
                        *flash &= b;
                    }
                }
                self.address += data.len();
                self.chunks += 1;
                self.reply(0x10);
            }
            0x29 => {
                if let Some(b) = self.flip_bit_at.take().and_then(|a| self.flash.get_mut(a)) {
                    *b ^= 0x01;
                }
                let mut view = self.flash.clone();
                if let Some(lead) = self.lead {
                    view.iter_mut().zip(lead).for_each(|(b, lead)| *b = lead);
                }
                self.output.extend(crc::update(0, &view).to_le_bytes());
                self.reply(0x10);
            }
            0x30 => {
                if let Some(lead) = self.lead.take() {
                    for (b, lead) in self.flash.iter_mut().zip(lead) {
                        *b &= lead;
                    }
                }
                self.reply(0x10);
                self.booted = self.bootable();
            }
            // Unknown: no answer.
            _ => {}
        }
        true
    }
}

impl io::Write for FakeBootloader {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.disconnected {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.input.extend_from_slice(buf);
        while self.step() {}
        Ok(buf.len())
    }
    /// On a real port this waits without a timeout: the update must never call it.
    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::other("flush can block forever"))
    }
}

impl io::Read for FakeBootloader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.output.is_empty() {
            return Err(if self.disconnected {
                io::ErrorKind::BrokenPipe
            } else {
                io::ErrorKind::TimedOut
            }
            .into());
        }
        let n = buf.len().min(self.output.len());
        for (b, out) in buf.iter_mut().zip(self.output.drain(..n)) {
            *b = out;
        }
        Ok(n)
    }
}

impl Port for FakeBootloader {
    fn set_timeout(&mut self, _: Duration) -> io::Result<()> {
        Ok(())
    }
    fn clear_input(&mut self) -> io::Result<()> {
        self.output.clear();
        Ok(())
    }
}
