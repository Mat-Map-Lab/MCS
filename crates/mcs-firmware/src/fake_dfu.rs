//! An STM32 ROM boot loader in DFU mode, in memory, for tests. It follows AN3156:
//! - A DNLOAD runs at the next GETSTATUS, which answers dfuDNBUSY; the GETSTATUS after that
//!   gives the result.
//! - Downloads are accepted only from dfuIDLE / dfuDNLOAD-IDLE, uploads only from dfuIDLE /
//!   dfuUPLOAD-IDLE; anything else stalls.
//! - Addresses are `(wValue - 2) * length + pointer`.
//! - Flash is written as real flash is: bits only go from 1 to 0, so a write without an erase
//!   shows.
//! - A zero-length DNLOAD leaves DFU (the chip disconnects).
//!
//! Faults: read protection, a failing erase, a bit flipped on write, and unplugging after some
//! writes. Every request is logged, so tests can check what was never sent.

use dfu_core::{State, Status};

use crate::dfu::{FLASH_BASE, Target, Usb};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    None,
    SetAddress(u32),
    Erase(u32),
    MassErase,
    Write { address: u32, len: usize },
    Leave,
}

pub struct FakeDfu {
    pub target: Target,
    pub flash: Vec<u8>,
    pub pointer: u32,
    pub state: State,
    pub status: Status,
    pending: Pending,
    /// Bytes received by the last DNLOAD, written when it runs.
    data: Vec<u8>,
    /// Requests seen: "erase 0x08000000", "write 0x08000000 2048", "read …", "leave 0x08000000",
    /// "mass erase", "unprotect", "clrstatus".
    pub log: Vec<String>,
    /// The chip left DFU (where it jumped), or was unplugged (None, and `gone`).
    pub left: Option<u32>,
    pub gone: bool,
    pub read_protected: bool,
    pub fail_erase: bool,
    /// Flash offset whose bit 0 is flipped when written.
    pub flip_bit_at: Option<usize>,
    /// The board is unplugged after this many writes.
    pub unplug_after_writes: Option<usize>,
    writes: usize,
}

impl FakeDfu {
    /// A chip with this flash layout (the example in AN3156's dfu-util listing: 4×16 KiB,
    /// 64 KiB, 7×128 KiB), filled with an old program (0x5A).
    #[allow(clippy::unwrap_used)] // only tests make one
    pub fn new() -> FakeDfu {
        let target = Target::parse("@Internal Flash  /0x08000000/04*016Kg,01*064Kg,07*128Kg", 2048).unwrap();
        let size = target.pages.iter().sum::<u32>() as usize;
        FakeDfu {
            target,
            flash: vec![0x5A; size],
            pointer: FLASH_BASE,
            state: State::DfuIdle,
            status: Status::Ok,
            pending: Pending::None,
            data: Vec::new(),
            log: Vec::new(),
            left: None,
            gone: false,
            read_protected: false,
            fail_erase: false,
            flip_bit_at: None,
            unplug_after_writes: None,
            writes: 0,
        }
    }

    /// The flash at `address`.
    pub fn at(&self, address: u32, len: usize) -> &[u8] {
        let o = (address - FLASH_BASE) as usize;
        self.flash.get(o..o + len).unwrap_or_default()
    }

    fn offset(&self, address: u32, len: usize) -> Option<usize> {
        let o = address.checked_sub(FLASH_BASE)? as usize;
        (o + len <= self.flash.len()).then_some(o)
    }

    /// The page holding `address`: (offset, size).
    fn page(&self, address: u32) -> Option<(usize, usize)> {
        let o = address.checked_sub(FLASH_BASE)? as usize;
        let mut at = 0usize;
        for &p in &self.target.pages {
            if o < at + p as usize {
                return Some((at, p as usize));
            }
            at += p as usize;
        }
        None
    }

    fn error(&mut self, status: Status) {
        self.state = State::DfuError;
        self.status = status;
    }

    /// Runs the pending command (at GETSTATUS).
    fn run(&mut self) {
        let pending = std::mem::replace(&mut self.pending, Pending::None);
        self.state = State::DfuDnloadIdle;
        self.status = Status::Ok;
        match pending {
            Pending::None => {}
            Pending::SetAddress(a) => match self.offset(a, 0) {
                Some(_) => self.pointer = a,
                None => self.error(Status::ErrTarget),
            },
            Pending::Erase(a) => {
                if self.read_protected {
                    return self.error(Status::ErrVendor);
                }
                if self.fail_erase {
                    return self.error(Status::ErrErase);
                }
                match self.page(a) {
                    Some((o, n)) => self.flash.iter_mut().skip(o).take(n).for_each(|b| *b = 0xFF),
                    None => self.error(Status::ErrTarget),
                }
            }
            Pending::MassErase => self.flash.fill(0xFF),
            Pending::Write { address, len } => {
                if self.read_protected {
                    return self.error(Status::ErrVendor);
                }
                let Some(o) = self.offset(address, len) else {
                    return self.error(Status::ErrTarget);
                };
                for (i, (flash, b)) in self.flash.iter_mut().skip(o).zip(&self.data).enumerate() {
                    let flip = if self.flip_bit_at == Some(o + i) { 1 } else { 0 };
                    *flash &= b ^ flip;
                }
                self.writes += 1;
                if self.unplug_after_writes == Some(self.writes) {
                    self.gone = true;
                }
            }
            Pending::Leave => {
                self.state = State::DfuManifest;
                self.left = Some(self.pointer);
                self.log.push(format!("leave 0x{:08x}", self.pointer));
            }
        }
    }
}

impl Default for FakeDfu {
    fn default() -> Self {
        FakeDfu::new()
    }
}

const STALL: &str = "stalled";

impl Usb for FakeDfu {
    fn control_in(&mut self, request: u8, value: u16, length: u16) -> Result<Vec<u8>, String> {
        if self.gone || self.left.is_some() && request != 3 {
            return Err("the device is gone".into());
        }
        match request {
            // GETSTATUS: runs a pending DNLOAD (answering busy), else reports.
            3 => {
                if self.gone {
                    return Err("the device is gone".into());
                }
                if self.pending != Pending::None {
                    let leaving = self.pending == Pending::Leave;
                    self.run();
                    if leaving {
                        return Ok(vec![u8::from(self.status), 0, 0, 0, u8::from(self.state), 0]);
                    }
                    let shown = if self.state == State::DfuError { self.state } else { State::DfuDnbusy };
                    return Ok(vec![u8::from(self.status), 0, 0, 0, u8::from(shown), 0]);
                }
                if self.left.is_some() {
                    return Err("the device is gone".into());
                }
                Ok(vec![u8::from(self.status), 0, 0, 0, u8::from(self.state), 0])
            }
            // UPLOAD
            2 => {
                if !matches!(self.state, State::DfuIdle | State::DfuUploadIdle) || value < 2 {
                    return Err(STALL.into());
                }
                if self.read_protected {
                    self.error(Status::ErrVendor);
                    return Err(STALL.into());
                }
                let len = usize::from(length);
                let address = self.pointer + u32::from(value - 2) * u32::from(length);
                self.log.push(format!("read 0x{address:08x} {len}"));
                let Some(o) = self.offset(address, len) else {
                    self.error(Status::ErrTarget);
                    return Err(STALL.into());
                };
                self.state = State::DfuUploadIdle;
                self.flash.get(o..o + len).map(<[u8]>::to_vec).ok_or_else(|| STALL.into())
            }
            _ => Err(STALL.into()),
        }
    }

    fn control_out(&mut self, request: u8, value: u16, data: &[u8]) -> Result<(), String> {
        if self.gone || self.left.is_some() {
            return Err("the device is gone".into());
        }
        match request {
            // DNLOAD
            1 => {
                if !matches!(self.state, State::DfuIdle | State::DfuDnloadIdle) {
                    return Err(STALL.into());
                }
                self.pending = if data.is_empty() {
                    Pending::Leave
                } else if value == 0 {
                    match *data {
                        [0x21, a, b, c, d] => Pending::SetAddress(u32::from_le_bytes([a, b, c, d])),
                        [0x41, a, b, c, d] => {
                            let address = u32::from_le_bytes([a, b, c, d]);
                            self.log.push(format!("erase 0x{address:08x}"));
                            Pending::Erase(address)
                        }
                        [0x41] => {
                            self.log.push("mass erase".into());
                            Pending::MassErase
                        }
                        [0x92] => {
                            self.log.push("unprotect".into());
                            return Err(STALL.into());
                        }
                        _ => return Err(STALL.into()),
                    }
                } else if value >= 2 {
                    let address = self.pointer + u32::from(value - 2) * data.len() as u32;
                    self.log.push(format!("write 0x{address:08x} {}", data.len()));
                    self.data = data.to_vec();
                    Pending::Write { address, len: data.len() }
                } else {
                    return Err(STALL.into());
                };
                self.state = State::DfuDnloadSync;
                Ok(())
            }
            // CLRSTATUS
            4 => {
                self.log.push("clrstatus".into());
                self.state = State::DfuIdle;
                self.status = Status::Ok;
                Ok(())
            }
            // ABORT
            6 => {
                self.pending = Pending::None;
                if self.state != State::DfuError {
                    self.state = State::DfuIdle;
                }
                Ok(())
            }
            _ => Err(STALL.into()),
        }
    }
}
