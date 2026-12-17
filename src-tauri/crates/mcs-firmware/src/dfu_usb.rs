//! The STM32 DFU device over USB (nusb), for [`crate::dfu::install`].
//!
//! On Windows the device needs the WinUSB driver, which Windows does not pick on its own for the
//! chip's DFU mode. dfu-util's documentation says the same for libusb: "on Windows you have to
//! register the device with the WinUSB driver". Zadig installs it. [`devices`] says which driver
//! each board has, so the page can tell the user before anything is tried.

use std::time::Duration;

use nusb::MaybeFuture;
use nusb::transfer::{ControlIn, ControlOut, ControlType, Recipient};
use serde::Serialize;

use crate::dfu::{DFU_PID, ST_VID, Target, Usb};

/// The DFU interface class (application specific) and subclass (DFU).
const CLASS_APP: u8 = 0xFE;
const SUBCLASS_DFU: u8 = 0x01;
/// The DFU functional descriptor's type.
const FUNCTIONAL: u8 = 0x21;
/// bcdDFUVersion of ST's DfuSe (dfu-core's `DfuProtocol::new`).
const DFUSE_VERSION: (u8, u8) = (0x01, 0x1A);
const TIMEOUT: Duration = Duration::from_secs(5);

/// A board in the chip's DFU mode, as found on USB.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct DfuDevice {
    /// "STM32  BOOTLOADER" on most chips.
    pub product: Option<String>,
    pub serial: Option<String>,
    /// Windows: the driver bound to it ("WinUSB" is the one MCS can use); None elsewhere, or
    /// when it has none.
    pub driver: Option<String>,
    /// Why MCS can't use it, in words (a missing driver), or None.
    pub problem: Option<String>,
}

fn no_winusb(driver: Option<&str>) -> String {
    let has = driver.map(|d| format!(" (it has {d})")).unwrap_or_default();
    format!(
        "Windows has not given the board's DFU mode the WinUSB driver{has}. Install it once with Zadig (zadig.akeo.ie): choose \"STM32 BOOTLOADER\" (USB ID 0483 DF11) and WinUSB, then try again."
    )
}

#[cfg(windows)]
fn problem(info: &nusb::DeviceInfo) -> Option<String> {
    match info.driver() {
        Some(d) if d.eq_ignore_ascii_case("winusb") => None,
        d => Some(no_winusb(d)),
    }
}

#[cfg(not(windows))]
fn problem(_info: &nusb::DeviceInfo) -> Option<String> {
    None
}

fn driver(info: &nusb::DeviceInfo) -> Option<String> {
    #[cfg(windows)]
    {
        info.driver().map(str::to_string)
    }
    #[cfg(not(windows))]
    {
        let _ = info;
        None
    }
}

fn find() -> Result<Vec<nusb::DeviceInfo>, String> {
    Ok(nusb::list_devices()
        .wait()
        .map_err(|e| format!("Could not list USB devices: {e}"))?
        .filter(|d| d.vendor_id() == ST_VID && d.product_id() == DFU_PID)
        .collect())
}

/// Boards in DFU mode now.
pub fn devices() -> Result<Vec<DfuDevice>, String> {
    Ok(find()?
        .iter()
        .map(|d| DfuDevice {
            product: d.product_string().map(str::to_string),
            serial: d.serial_number().map(str::to_string),
            driver: driver(d),
            problem: problem(d),
        })
        .collect())
}

/// The DFU interface of the one board in DFU mode, set to its internal flash.
pub struct UsbDfu {
    interface: nusb::Interface,
}

impl Usb for UsbDfu {
    fn control_in(&mut self, request: u8, value: u16, length: u16) -> Result<Vec<u8>, String> {
        let req = ControlIn {
            control_type: ControlType::Class,
            recipient: Recipient::Interface,
            request,
            value,
            index: u16::from(self.interface.interface_number()),
            length,
        };
        self.interface.control_in(req, TIMEOUT).wait().map_err(|e| e.to_string())
    }

    fn control_out(&mut self, request: u8, value: u16, data: &[u8]) -> Result<(), String> {
        let req = ControlOut {
            control_type: ControlType::Class,
            recipient: Recipient::Interface,
            request,
            value,
            index: u16::from(self.interface.interface_number()),
            data,
        };
        self.interface.control_out(req, TIMEOUT).wait().map_err(|e| e.to_string())
    }
}

/// Opens the one board in DFU mode and selects its internal flash. Refused when there is none,
/// more than one (which one would be written?), or no driver MCS can use.
pub fn open() -> Result<(UsbDfu, Target), String> {
    let found = find()?;
    let info = match found.as_slice() {
        [] => {
            let hint = if cfg!(windows) {
                " On Windows it also needs the WinUSB driver (install it once with Zadig)."
            } else {
                ""
            };
            return Err(format!(
                "No board in DFU mode was found. Hold the board's BOOT button while plugging in its USB cable (USB ID 0483:DF11).{hint}"
            ));
        }
        [one] => one,
        _ => return Err("More than one board is in DFU mode: unplug all but the one to write.".into()),
    };
    if let Some(p) = problem(info) {
        return Err(p);
    }
    let number = info
        .interfaces()
        .find(|i| i.class() == CLASS_APP && i.subclass() == SUBCLASS_DFU)
        .map(|i| i.interface_number())
        .ok_or("The board has no DFU interface")?;
    let device = info.open().wait().map_err(|e| format!("Could not open the board: {e}"))?;
    let interface = device
        .claim_interface(number)
        .wait()
        .map_err(|e| format!("Could not use the board's DFU interface: {e}"))?;

    let lang = device
        .get_string_descriptor_supported_languages(TIMEOUT)
        .wait()
        .ok()
        .and_then(|mut l| l.next())
        .unwrap_or(nusb::descriptors::language_id::US_ENGLISH);
    // Each alternate setting is one memory (internal flash, option bytes, OTP…), named by its
    // string; the first is the internal flash on every STM32 (AN3156's examples).
    let mut chosen = None;
    let mut functional = None;
    for alt in interface.descriptors() {
        if functional.is_none() {
            functional = alt
                .descriptors()
                .find(|d| d.descriptor_type() == FUNCTIONAL)
                .and_then(|d| dfu_core::functional_descriptor::FunctionalDescriptor::from_bytes(&d))
                .and_then(Result::ok);
        }
        let Some(index) = alt.string_index() else { continue };
        let name = device.get_string_descriptor(index, lang, TIMEOUT).wait().unwrap_or_default();
        if name.trim_start_matches('@').trim_start().starts_with("Internal Flash") && chosen.is_none() {
            chosen = Some((alt.alternate_setting(), name));
        }
    }
    let (alt, name) = chosen.ok_or("The board's DFU mode offers no internal flash")?;
    let functional = functional.ok_or("The board's DFU mode does not describe itself (no functional descriptor)")?;
    if functional.dfu_version != DFUSE_VERSION {
        return Err("This DFU device is not an STM32's own DFU mode (it does not speak DfuSe).".into());
    }
    interface
        .set_alt_setting(alt)
        .wait()
        .map_err(|e| format!("Could not select the board's internal flash: {e}"))?;
    let target = Target::parse(&name, functional.transfer_size)?;
    log::info!("firmware: DFU device {name:?}, transfer size {}", functional.transfer_size);
    Ok((UsbDfu { interface }, target))
}
