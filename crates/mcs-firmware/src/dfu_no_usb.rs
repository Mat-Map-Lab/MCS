//! [`crate::dfu_usb`] in a browser: a page reaches no USB boards.

use std::convert::Infallible;

use serde::Serialize;

use crate::dfu::{Target, Usb};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DfuDevice {
    pub product: Option<String>,
    pub serial: Option<String>,
    pub driver: Option<String>,
    pub problem: Option<String>,
}

pub fn devices() -> Result<Vec<DfuDevice>, String> {
    Ok(Vec::new())
}

/// Never made.
pub struct UsbDfu(Infallible);

impl Usb for UsbDfu {
    fn control_in(&mut self, _request: u8, _value: u16, _length: u16) -> Result<Vec<u8>, String> {
        match self.0 {}
    }

    fn control_out(&mut self, _request: u8, _value: u16, _data: &[u8]) -> Result<(), String> {
        match self.0 {}
    }
}

pub fn open() -> Result<(UsbDfu, Target), String> {
    Err("Boards can't be reached from the browser: use MCS on the PC.".into())
}
