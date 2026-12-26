//! Game controllers read as raw HID devices (Windows): joysticks, throttles, pedals, wheels and
//! gamepads that aren't XInput (VKB, Thrustmaster, Virpil, Logitech, ...).
//!
//! How (Microsoft's HID documentation, "Interpreting HID reports" and the hidpi.h / hidsdi.h
//! reference):
//! - The HID device interfaces present (`CM_Get_Device_Interface_ListW` with
//!   GUID_DEVINTERFACE_HID). Each is opened without access to read its top-level collection
//!   (`HidP_GetCaps`); only Generic Desktop Joystick (0x04), Game Pad (0x05) and Multi-axis
//!   Controller (0x08) are kept (keyboards and mice are never opened for reading). A path with
//!   "IG_" is an XInput gamepad's own HID device: skipped, XInput reads it.
//! - Its axes, hats and buttons come from its input value and button caps (`HidP_GetValueCaps`,
//!   `HidP_GetButtonCaps`): axes are the Generic Desktop X to Wheel (0x30-0x38) and the
//!   Simulation Controls Rudder, Throttle, Accelerator, Brake, Steering; hats Generic Desktop Hat
//!   Switch (0x39); buttons the Button page (0x09).
//! - Each device has a thread that reads its input reports (overlapped `ReadFile`, which
//!   delivers reports whether or not an MCS window has focus) and decodes them with
//!   `HidP_GetUsageValue` / `HidP_GetUsages`. A device that sends reports only when something
//!   moves is asked for its state once when opened (`HidD_GetInputReport`; not every device
//!   answers: then it counts as not heard until its first report). A failed read means the device
//!   went (unplugged): it reads as gone.
//! - A device may split its axes and buttons over several reports, each sent on its own
//!   ([`Reports`]): one changes nothing the others told, and an axis no report has brought yet is
//!   unread ([`PadState::unread`]), not centered.

use std::collections::{BTreeMap, BTreeSet};

use crate::pad::{AxisInfo, AxisKind, PadInfo, PadKind, PadState};

/// Generic Desktop (0x01) and Simulation Controls (0x02) usages read as axes, in MCS's order.
pub fn axis_kind(page: u16, usage: u16) -> Option<AxisKind> {
    Some(match (page, usage) {
        (0x01, 0x30) => AxisKind::X,
        (0x01, 0x31) => AxisKind::Y,
        (0x01, 0x32) => AxisKind::Z,
        (0x01, 0x33) => AxisKind::Rx,
        (0x01, 0x34) => AxisKind::Ry,
        (0x01, 0x35) => AxisKind::Rz,
        (0x01, 0x36) => AxisKind::Slider,
        (0x01, 0x37) => AxisKind::Dial,
        (0x01, 0x38) => AxisKind::Wheel,
        (0x02, 0xBA) => AxisKind::Rudder,
        (0x02, 0xBB) => AxisKind::Throttle,
        (0x02, 0xC4) => AxisKind::Accelerator,
        (0x02, 0xC5) => AxisKind::Brake,
        (0x02, 0xC8) => AxisKind::Steering,
        _ => return None,
    })
}

/// A value field's logical range as the device gives it, made usable: a descriptor whose
/// maximum isn't above its minimum (an unsigned maximum read as negative) uses the field's bit
/// size instead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub min: i64,
    pub max: i64,
    pub bits: u16,
}

impl Range {
    pub fn new(min: i32, max: i32, bits: u16) -> Range {
        let bits = bits.clamp(1, 32);
        if max > min {
            Range {
                min: min as i64,
                max: max as i64,
                bits,
            }
        } else {
            Range {
                min: 0,
                max: (1i64 << bits) - 1,
                bits,
            }
        }
    }

    /// The raw field (HidP_GetUsageValue gives it unsigned) as its logical value.
    pub fn value(&self, raw: u32) -> i64 {
        if self.min < 0 && self.bits < 32 {
            let shift = 64 - self.bits as u32;
            ((raw as i64) << shift) >> shift
        } else if self.min < 0 {
            raw as i32 as i64
        } else {
            raw as i64
        }
    }

    /// As -1 (minimum) to 1 (maximum).
    pub fn axis(&self, raw: u32) -> f32 {
        let v = self.value(raw).clamp(self.min, self.max);
        ((v - self.min) as f64 / (self.max - self.min) as f64 * 2.0 - 1.0) as f32
    }

    /// A hat switch as [up, right, down, left] held: 8 positions clockwise from up (4-position
    /// hats: every other one); outside the range, centered.
    pub fn hat(&self, raw: u32) -> [bool; 4] {
        let v = self.value(raw);
        if v < self.min || v > self.max {
            return [false; 4];
        }
        let count = self.max - self.min + 1;
        let p = (v - self.min) * 8 / count.max(1);
        [matches!(p, 7 | 0 | 1), matches!(p, 1..=3), matches!(p, 3..=5), matches!(p, 5..=7)]
    }
}

/// Names for a device's axes: their kind's name, numbered when there are more than one ("Slider
/// 2").
pub fn axis_infos(kinds: &[AxisKind]) -> Vec<AxisInfo> {
    kinds
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let total = kinds.iter().filter(|x| *x == k).count();
            let nth = kinds.iter().take(i).filter(|x| *x == k).count() + 1;
            let name = if total > 1 { format!("{} {nth}", k.label()) } else { k.label().to_string() };
            AxisInfo {
                name,
                lever: k.lever(),
                kind: Some(*k),
            }
        })
        .collect()
}

/// Whether an axis is read the other way: a HID stick reads forward as its Y axis's low value,
/// flipped so forward is positive (as XInput). Only Y: Ry is as often a toe brake as a stick.
pub fn flip(k: AxisKind) -> bool {
    k == AxisKind::Y
}

/// Button names: the Button page usages ("Button 1"), then each hat's four directions.
pub fn button_names(usages: &[u16], hats: usize) -> Vec<String> {
    let mut names: Vec<String> = usages.iter().map(|u| format!("Button {u}")).collect();
    for h in 0..hats {
        let hat = if hats > 1 { format!("Hat {}", h + 1) } else { "Hat".into() };
        names.extend(["up", "right", "down", "left"].map(|d| format!("{hat} {d}")));
    }
    names
}

/// A device's id: vendor and product, with its serial number when it has one; `#2`, `#3` for
/// more of the same without one (`taken`: the ids already used).
pub fn device_id(vendor: u16, product: u16, serial: &str, taken: &[String]) -> String {
    let base = if serial.is_empty() {
        format!("hid:{vendor:04x}:{product:04x}")
    } else {
        format!("hid:{vendor:04x}:{product:04x}:{serial}")
    };
    if !taken.contains(&base) {
        return base;
    }
    let mut n = 2u64;
    loop {
        let id = format!("{base}#{n}");
        if !taken.contains(&id) {
            return id;
        }
        n += 1;
    }
}

/// The descriptor-derived description of a device, before it is read.
pub fn pad_info(id: String, name: String, axes: &[AxisKind], buttons: &[u16], hats: usize) -> PadInfo {
    PadInfo {
        id,
        name,
        kind: PadKind::Joystick,
        axes: axis_infos(axes),
        buttons: button_names(buttons, hats),
    }
}

/// Devices with a stick (X and Y axes) first, so the first one, the default for a new setup, is
/// a joystick rather than pedals or a throttle. Otherwise in the order found.
pub fn sticks_first(devices: &mut [PadInfo]) {
    devices.sort_by_key(|d| !(d.axis(AxisKind::X).is_some() && d.axis(AxisKind::Y).is_some()));
}

/// What a device last reported (shared with its reader thread).
#[derive(Debug, Clone)]
pub enum Reading {
    /// Nothing yet.
    Waiting,
    Live(PadState),
    /// Unplugged, or a read failed.
    Gone,
}

/// A device's state, put together from its reports. A new one each time the device is opened:
/// nothing is known of it then.
pub struct Reports {
    state: PadState,
    /// How many of the buttons are the Button page's; the hats' come after them.
    buttons: usize,
    /// The buttons held, by the id of the report that said so.
    held: BTreeMap<u8, Vec<usize>>,
}

impl Reports {
    pub fn new(axes: usize, buttons: usize, hats: usize) -> Reports {
        let state = PadState {
            axes: vec![0.0; axes],
            buttons: vec![false; buttons + 4 * hats],
            unread: (0..axes).filter_map(|i| u8::try_from(i).ok()).collect(),
        };
        Reports {
            state,
            buttons,
            held: BTreeMap::new(),
        }
    }

    pub fn state(&self) -> &PadState {
        &self.state
    }

    pub fn axis(&mut self, i: usize, value: f32) {
        let Some(axis) = self.state.axes.get_mut(i) else { return };
        *axis = value;
        self.state.unread.retain(|u| usize::from(*u) != i);
    }

    /// A hat, whose four buttons begin at `first`.
    pub fn hat(&mut self, first: usize, held: [bool; 4]) {
        for (button, held) in self.state.buttons.iter_mut().skip(first).zip(held) {
            *button = held;
        }
    }

    /// The buttons report `id` says are held, of those it carries.
    pub fn buttons(&mut self, id: u8, held: Vec<usize>) {
        self.held.insert(id, held);
        let held: BTreeSet<usize> = self.held.values().flatten().copied().collect();
        for (i, button) in self.state.buttons.iter_mut().take(self.buttons).enumerate() {
            *button = held.contains(&i);
        }
    }
}

#[cfg(windows)]
pub use windows::Hid;

#[cfg(not(windows))]
#[derive(Default)]
pub struct Hid;

#[cfg(not(windows))]
impl Hid {
    pub fn scan(&mut self) -> Vec<PadInfo> {
        Vec::new()
    }
    pub fn read(&mut self, _id: &str) -> Option<PadState> {
        None
    }
}

#[cfg(windows)]
mod windows {
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;

    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW, CR_BUFFER_SMALL, CR_SUCCESS,
    };
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{
        GUID_DEVINTERFACE_HID, HIDD_ATTRIBUTES, HIDP_BUTTON_CAPS, HIDP_CAPS, HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, HidD_FreePreparsedData, HidD_GetAttributes,
        HidD_GetInputReport, HidD_GetPreparsedData, HidD_GetProductString, HidD_GetSerialNumberString, HidP_GetButtonCaps, HidP_GetCaps, HidP_GetUsageValue,
        HidP_GetUsages, HidP_GetValueCaps, HidP_Input, PHIDP_PREPARSED_DATA,
    };
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GetLastError, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile};
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    use super::{Range, Reading, Reports, axis_kind, device_id, flip, pad_info};
    use crate::pad::{AxisKind, PadInfo, PadState};

    /// Every HID game controller on the PC, each read by its own thread.
    #[derive(Default)]
    pub struct Hid {
        devices: Vec<Device>,
        /// HID devices that aren't game controllers (or are XInput's), not looked at again.
        skip: HashSet<Vec<u16>>,
    }

    struct Device {
        path: Vec<u16>,
        info: PadInfo,
        reading: Arc<Mutex<Reading>>,
        quit: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for Device {
        fn drop(&mut self) {
            self.quit.store(true, Ordering::Relaxed);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    impl Hid {
        pub fn scan(&mut self) -> Vec<PadInfo> {
            let paths = interface_paths();
            self.devices
                .retain(|d| paths.contains(&d.path) && !matches!(*d.reading.lock().unwrap_or_else(|p| p.into_inner()), Reading::Gone));
            self.skip.retain(|p| paths.contains(p));
            for path in paths {
                if self.skip.contains(&path) || self.devices.iter().any(|d| d.path == path) {
                    continue;
                }
                let taken: Vec<String> = self.devices.iter().map(|d| d.info.id.clone()).collect();
                match open(&path, &taken) {
                    Opened::Device(d) => {
                        log::info!(
                            "joystick: found {} ({}, {} axes, {} buttons)",
                            d.info.name,
                            d.info.id,
                            d.info.axes.len(),
                            d.info.buttons.len()
                        );
                        self.devices.push(d);
                    }
                    Opened::NotAController => {
                        self.skip.insert(path);
                    }
                    Opened::Failed => {}
                }
            }
            let mut all: Vec<PadInfo> = self.devices.iter().map(|d| d.info.clone()).collect();
            super::sticks_first(&mut all);
            all
        }

        pub fn read(&mut self, id: &str) -> Option<PadState> {
            let d = self.devices.iter().find(|d| d.info.id == id)?;
            match &*d.reading.lock().unwrap_or_else(|p| p.into_inner()) {
                Reading::Live(s) => Some(s.clone()),
                _ => None,
            }
        }
    }

    /// The HID device interface paths present, each ending in its 0.
    fn interface_paths() -> Vec<Vec<u16>> {
        for _ in 0..3 {
            let mut len = 0u32;
            // SAFETY: plain out-parameter; the GUID is a static.
            if unsafe { CM_Get_Device_Interface_List_SizeW(&mut len, &GUID_DEVINTERFACE_HID, std::ptr::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) }
                != CR_SUCCESS
            {
                return Vec::new();
            }
            let mut buf = vec![0u16; len.max(1) as usize];
            // SAFETY: `buf` holds `len` UTF-16 units, as the call is told.
            let r = unsafe {
                CM_Get_Device_Interface_ListW(
                    &GUID_DEVINTERFACE_HID,
                    std::ptr::null(),
                    buf.as_mut_ptr(),
                    len,
                    CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
                )
            };
            if r == CR_BUFFER_SMALL {
                continue; // A device came in between the two calls.
            }
            if r != CR_SUCCESS {
                return Vec::new();
            }
            return buf
                .split(|c| *c == 0)
                .filter(|s| !s.is_empty())
                .map(|s| s.iter().copied().chain([0]).collect())
                .collect();
        }
        Vec::new()
    }

    /// A HANDLE closed when dropped.
    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a handle this module opened and nothing else closes.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// Preparsed data freed when dropped.
    struct Preparsed(PHIDP_PREPARSED_DATA);
    impl Drop for Preparsed {
        fn drop(&mut self) {
            // SAFETY: from HidD_GetPreparsedData, freed once.
            unsafe { HidD_FreePreparsedData(self.0) };
        }
    }
    // SAFETY: preparsed data is a read-only blob; HidP_* functions only read it.
    unsafe impl Send for Preparsed {}
    // SAFETY: a file handle can be used from any thread.
    unsafe impl Send for Handle {}

    fn create(path: &[u16], access: u32, flags: u32) -> Option<Handle> {
        // SAFETY: `path` ends in 0.
        let h = unsafe {
            CreateFileW(
                path.as_ptr(),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                flags,
                std::ptr::null_mut(),
            )
        };
        (h != INVALID_HANDLE_VALUE && !h.is_null()).then_some(Handle(h))
    }

    fn wide_string(f: impl FnOnce(*mut core::ffi::c_void, u32) -> u8) -> String {
        let mut buf = [0u16; 128];
        if f(buf.as_mut_ptr().cast(), (buf.len() * 2) as u32) == 0 {
            return String::new();
        }
        let text = buf.split(|c| *c == 0).next().unwrap_or_default();
        String::from_utf16_lossy(text).trim().to_string()
    }

    /// One value field read into the state.
    #[derive(Clone, Copy)]
    struct Field {
        page: u16,
        usage: u16,
        report: u8,
        link: u16,
        range: Range,
        to: Slot,
    }

    #[derive(Clone, Copy)]
    enum Slot {
        /// Axis index, and whether it is read the other way.
        Axis(usize, bool),
        /// The first of the hat's four buttons.
        Hat(usize),
    }

    /// How a device's reports become a [`PadState`].
    struct Layout {
        fields: Vec<Field>,
        /// Button page usages, sorted (index = button index).
        buttons: Vec<u16>,
        /// The report ids that carry buttons.
        button_reports: Vec<u8>,
        /// The report ids the device uses (just 0 when it has none).
        reports: Vec<u8>,
        axes: usize,
        hats: usize,
        report_len: usize,
    }

    enum Opened {
        Device(Device),
        NotAController,
        Failed,
    }

    fn open(path: &[u16], taken: &[String]) -> Opened {
        if String::from_utf16_lossy(path).to_ascii_lowercase().contains("ig_") {
            return Opened::NotAController;
        }
        // No access: enough for the descriptor, allowed for every HID device.
        let Some(h) = create(path, 0, 0) else { return Opened::Failed };
        let mut pp: PHIDP_PREPARSED_DATA = 0;
        // SAFETY: an open HID handle; `pp` receives the data.
        if unsafe { HidD_GetPreparsedData(h.0, &mut pp) } == 0 {
            return Opened::NotAController;
        }
        let pp = Preparsed(pp);
        let mut caps: HIDP_CAPS = Default::default();
        // SAFETY: valid preparsed data.
        if unsafe { HidP_GetCaps(pp.0, &mut caps) } != HIDP_STATUS_SUCCESS || caps.UsagePage != 0x01 || !matches!(caps.Usage, 0x04 | 0x05 | 0x08) {
            return Opened::NotAController;
        }
        let Some(layout) = layout(&pp, &caps) else { return Opened::NotAController };
        let mut attrs = HIDD_ATTRIBUTES {
            Size: size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        // SAFETY: an open HID handle and a sized struct.
        unsafe { HidD_GetAttributes(h.0, &mut attrs) };
        // SAFETY: buffers sized as told (wide_string).
        let name = wide_string(|b, n| unsafe { HidD_GetProductString(h.0, b, n) });
        let serial = wide_string(|b, n| unsafe { HidD_GetSerialNumberString(h.0, b, n) });
        let name = if name.is_empty() {
            format!("Game controller {:04X}:{:04X}", attrs.VendorID, attrs.ProductID)
        } else {
            name
        };
        let id = device_id(attrs.VendorID, attrs.ProductID, &serial, taken);
        let kinds: Vec<AxisKind> = layout_kinds(&layout);
        let info = pad_info(id, name, &kinds, &layout.buttons, layout.hats);
        drop(h);
        let Some(reader) = create(path, GENERIC_READ, FILE_FLAG_OVERLAPPED) else {
            return Opened::Failed;
        };
        let reading = Arc::new(Mutex::new(Reading::Waiting));
        let quit = Arc::new(AtomicBool::new(false));
        let (r, q) = (reading.clone(), quit.clone());
        let thread = std::thread::Builder::new()
            .name("joystick-hid".into())
            .spawn(move || {
                let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read_loop(&reader, &pp, &layout, &r, &q)));
                if ok.is_err() || !q.load(Ordering::Relaxed) {
                    *r.lock().unwrap_or_else(|p| p.into_inner()) = Reading::Gone;
                }
            })
            .ok();
        if thread.is_none() {
            return Opened::Failed;
        }
        Opened::Device(Device {
            path: path.to_vec(),
            info,
            reading,
            quit,
            thread,
        })
    }

    /// The axis kinds in axis-index order.
    fn layout_kinds(l: &Layout) -> Vec<AxisKind> {
        let mut kinds = vec![AxisKind::X; l.axes];
        for f in &l.fields {
            if let (Slot::Axis(i, _), Some(k)) = (f.to, axis_kind(f.page, f.usage))
                && let Some(kind) = kinds.get_mut(i)
            {
                *kind = k;
            }
        }
        kinds
    }

    fn layout(pp: &Preparsed, caps: &HIDP_CAPS) -> Option<Layout> {
        let mut vcaps = vec![HIDP_VALUE_CAPS::default(); caps.NumberInputValueCaps as usize];
        let mut n = vcaps.len() as u16;
        // SAFETY: `vcaps` holds `n` entries.
        if n > 0 && unsafe { HidP_GetValueCaps(HidP_Input, vcaps.as_mut_ptr(), &mut n, pp.0) } != HIDP_STATUS_SUCCESS {
            return None;
        }
        vcaps.truncate(n as usize);
        let mut bcaps = vec![HIDP_BUTTON_CAPS::default(); caps.NumberInputButtonCaps as usize];
        let mut m = bcaps.len() as u16;
        // SAFETY: `bcaps` holds `m` entries.
        if m > 0 && unsafe { HidP_GetButtonCaps(HidP_Input, bcaps.as_mut_ptr(), &mut m, pp.0) } != HIDP_STATUS_SUCCESS {
            return None;
        }
        bcaps.truncate(m as usize);

        // Axes, sorted by page and usage, then hats.
        let mut axes: Vec<(u16, u16, u8, u16, Range)> = Vec::new();
        let mut hats: Vec<(u8, u16, u16, Range)> = Vec::new();
        for c in &vcaps {
            // SAFETY: the union member IsRange says is valid.
            let (lo, hi) = unsafe {
                if c.IsRange != 0 {
                    (c.Anonymous.Range.UsageMin, c.Anonymous.Range.UsageMax)
                } else {
                    (c.Anonymous.NotRange.Usage, c.Anonymous.NotRange.Usage)
                }
            };
            let range = Range::new(c.LogicalMin, c.LogicalMax, c.BitSize);
            for usage in lo..=hi {
                if c.UsagePage == 0x01 && usage == 0x39 {
                    hats.push((c.ReportID, c.LinkCollection, usage, range));
                } else if axis_kind(c.UsagePage, usage).is_some() && !axes.iter().any(|a| a.0 == c.UsagePage && a.1 == usage && a.3 == c.LinkCollection) {
                    axes.push((c.UsagePage, usage, c.ReportID, c.LinkCollection, range));
                }
            }
        }
        axes.sort_by_key(|a| (a.0, a.1, a.3));
        let mut buttons: Vec<u16> = Vec::new();
        let mut button_reports: Vec<u8> = Vec::new();
        for c in bcaps.iter().filter(|c| c.UsagePage == 0x09) {
            // SAFETY: as above.
            let (lo, hi) = unsafe {
                if c.IsRange != 0 {
                    (c.Anonymous.Range.UsageMin, c.Anonymous.Range.UsageMax)
                } else {
                    (c.Anonymous.NotRange.Usage, c.Anonymous.NotRange.Usage)
                }
            };
            buttons.extend(lo..=hi);
            button_reports.push(c.ReportID);
        }
        buttons.sort_unstable();
        buttons.dedup();
        button_reports.sort_unstable();
        button_reports.dedup();
        if axes.is_empty() && buttons.is_empty() && hats.is_empty() {
            return None;
        }
        let mut fields: Vec<Field> = axes
            .iter()
            .enumerate()
            .map(|(i, a)| Field {
                page: a.0,
                usage: a.1,
                report: a.2,
                link: a.3,
                range: a.4,
                to: Slot::Axis(i, axis_kind(a.0, a.1).is_some_and(flip)),
            })
            .collect();
        for (h, hat) in hats.iter().enumerate() {
            fields.push(Field {
                page: 0x01,
                usage: hat.2,
                report: hat.0,
                link: hat.1,
                range: hat.3,
                to: Slot::Hat(buttons.len() + 4 * h),
            });
        }
        let mut reports: Vec<u8> = fields.iter().map(|f| f.report).chain(button_reports.iter().copied()).collect();
        reports.sort_unstable();
        reports.dedup();
        Some(Layout {
            axes: axes.len(),
            hats: hats.len(),
            fields,
            buttons,
            button_reports,
            reports,
            report_len: caps.InputReportByteLength as usize,
        })
    }

    /// Decode one input report into `s`: only the fields that report carries.
    fn apply(l: &Layout, pp: &Preparsed, report: &mut [u8], s: &mut Reports) {
        let id = report.first().copied().unwrap_or(0);
        let len = report.len() as u32;
        for f in l.fields.iter().filter(|f| f.report == id) {
            let mut raw = 0u32;
            // SAFETY: `report` is a whole input report of the device `pp` describes.
            if unsafe { HidP_GetUsageValue(HidP_Input, f.page, f.link, f.usage, &mut raw, pp.0, report.as_ptr(), len) } != HIDP_STATUS_SUCCESS {
                continue;
            }
            match f.to {
                Slot::Axis(i, flipped) => s.axis(i, if flipped { -f.range.axis(raw) } else { f.range.axis(raw) }),
                Slot::Hat(b) => s.hat(b, f.range.hat(raw)),
            }
        }
        if l.button_reports.contains(&id) {
            let mut usages = vec![0u16; l.buttons.len().max(1)];
            let mut n = usages.len() as u32;
            // SAFETY: as above; `usages` holds `n` entries.
            if unsafe { HidP_GetUsages(HidP_Input, 0x09, 0, usages.as_mut_ptr(), &mut n, pp.0, report.as_mut_ptr(), len) } == HIDP_STATUS_SUCCESS {
                s.buttons(id, usages.iter().take(n as usize).filter_map(|u| l.buttons.binary_search(u).ok()).collect());
            }
        }
    }

    fn read_loop(h: &Handle, pp: &Preparsed, l: &Layout, reading: &Mutex<Reading>, quit: &AtomicBool) {
        let set = |r: Reading| *reading.lock().unwrap_or_else(|p| p.into_inner()) = r;
        let mut reports = Reports::new(l.axes, l.buttons.len(), l.hats);
        let mut buf = vec![0u8; l.report_len.max(1)];
        // The state now, for a device that only reports changes.
        let mut heard = false;
        for id in &l.reports {
            buf.fill(0);
            if let Some(first) = buf.first_mut() {
                *first = *id;
            }
            // SAFETY: `buf` is one input report long.
            if unsafe { HidD_GetInputReport(h.0, buf.as_mut_ptr().cast(), buf.len() as u32) } != 0 {
                apply(l, pp, &mut buf, &mut reports);
                heard = true;
            }
        }
        if heard {
            set(Reading::Live(reports.state().clone()));
        }
        // SAFETY: an unnamed manual-reset event, closed below.
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return;
        }
        let event = Handle(event);
        while !quit.load(Ordering::Relaxed) {
            let mut ov = OVERLAPPED {
                hEvent: event.0,
                ..Default::default()
            };
            let mut got = 0u32;
            // SAFETY: `buf` and `ov` outlive the read: it is waited for (or cancelled and waited
            // for) before either is touched again.
            let started = unsafe { ReadFile(h.0, buf.as_mut_ptr(), buf.len() as u32, std::ptr::null_mut(), &mut ov) } != 0;
            if !started && unsafe { GetLastError() } != ERROR_IO_PENDING {
                return;
            }
            loop {
                // SAFETY: a valid event.
                if unsafe { WaitForSingleObject(event.0, 100) } == WAIT_OBJECT_0 {
                    break;
                }
                if quit.load(Ordering::Relaxed) {
                    // SAFETY: cancel our read, then wait for it to finish with `buf`.
                    unsafe {
                        CancelIoEx(h.0, &ov);
                        GetOverlappedResult(h.0, &ov, &mut got, 1);
                    }
                    return;
                }
            }
            // SAFETY: the read finished (its event is set).
            if unsafe { GetOverlappedResult(h.0, &ov, &mut got, 0) } == 0 {
                return; // Unplugged.
            }
            if got as usize == buf.len() {
                apply(l, pp, &mut buf, &mut reports);
                set(Reading::Live(reports.state().clone()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_scale_to_minus_one_to_one() {
        let r = Range::new(0, 65535, 16);
        assert_eq!(r.axis(0), -1.0);
        assert_eq!(r.axis(65535), 1.0);
        assert!(r.axis(32768).abs() < 1e-4);
        // A signed 8-bit field: -127..127, raw bytes as the report has them.
        let s = Range::new(-127, 127, 8);
        assert_eq!(s.value(0x81), -127);
        assert_eq!(s.axis(0x81), -1.0);
        assert_eq!(s.axis(0x7F), 1.0);
        // An unsigned maximum read as negative: the bit size decides.
        let u = Range::new(0, -1, 16);
        assert_eq!((u.min, u.max), (0, 65535));
        assert_eq!(u.axis(65535), 1.0);
    }

    #[test]
    fn hats_are_four_buttons() {
        let eight = Range::new(0, 7, 4);
        assert_eq!(eight.hat(0), [true, false, false, false]);
        assert_eq!(eight.hat(1), [true, true, false, false], "up-right");
        assert_eq!(eight.hat(4), [false, false, true, false]);
        assert_eq!(eight.hat(7), [true, false, false, true]);
        assert_eq!(eight.hat(8), [false; 4], "the null value: centered");
        assert_eq!(eight.hat(15), [false; 4]);
        let four = Range::new(0, 3, 4);
        assert_eq!(four.hat(1), [false, true, false, false]);
        let one_based = Range::new(1, 8, 4);
        assert_eq!(one_based.hat(1), [true, false, false, false]);
        assert_eq!(one_based.hat(0), [false; 4]);
    }

    #[test]
    fn a_report_changes_only_what_it_carries() {
        // Two axes, buttons 0 to 3, a hat (4 to 7). Report 1: axis 0, buttons 0 and 1, the hat;
        // report 2: axis 1, buttons 2 and 3.
        let mut r = Reports::new(2, 4, 1);
        let held = |r: &Reports| r.state().buttons.iter().enumerate().filter(|b| *b.1).map(|b| b.0).collect::<Vec<_>>();
        assert_eq!((r.state().unread.as_slice(), held(&r)), (&[0, 1][..], vec![]));
        r.axis(0, 0.5);
        r.buttons(1, vec![0]);
        r.hat(4, [true, false, false, false]);
        assert!(r.state().is_read(0) && !r.state().is_read(1), "report 2 hasn't come");
        r.axis(1, -1.0);
        r.buttons(2, vec![3]);
        assert_eq!(r.state().axes, [0.5, -1.0]);
        assert!(r.state().unread.is_empty());
        assert_eq!(held(&r), [0, 3, 4], "report 1's are still held");
        r.buttons(1, vec![1]);
        assert_eq!(held(&r), [1, 3, 4]);
        r.buttons(2, vec![]);
        r.hat(4, [false; 4]);
        assert_eq!(held(&r), [1]);
        // A button both carry is held while either says so.
        r.buttons(2, vec![1]);
        r.buttons(1, vec![]);
        assert_eq!(held(&r), [1]);
        r.buttons(2, vec![]);
        assert!(held(&r).is_empty());
        // Opened again: nothing is known of it.
        assert_eq!(Reports::new(2, 4, 1).state().unread, [0, 1]);
    }

    #[test]
    fn a_device_with_one_report_is_read_whole() {
        let mut r = Reports::new(2, 2, 0);
        for (x, held) in [(0.25, vec![0, 1]), (0.5, vec![1]), (0.0, vec![])] {
            r.axis(0, x);
            r.axis(1, -x);
            r.buttons(0, held.clone());
            let s = r.state();
            assert_eq!((s.axes.as_slice(), s.unread.is_empty()), (&[x, -x][..], true));
            assert_eq!(s.buttons, [held.contains(&0), held.contains(&1)]);
        }
    }

    #[test]
    fn names_ids_and_flipped_axes() {
        let info = pad_info(
            "hid:231d:0200".into(),
            "VKBsim Gladiator".into(),
            &[AxisKind::X, AxisKind::Y, AxisKind::Rz, AxisKind::Slider, AxisKind::Slider],
            &[1, 2, 3],
            1,
        );
        let names: Vec<&str> = info.axes.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["X axis", "Y axis", "Z rotation (twist)", "Slider 1", "Slider 2"]);
        assert!(info.axes[3].lever && !info.axes[2].lever);
        assert_eq!(
            info.buttons,
            ["Button 1", "Button 2", "Button 3", "Hat up", "Hat right", "Hat down", "Hat left"]
        );
        assert!(flip(AxisKind::Y) && !flip(AxisKind::X));
        assert_eq!(device_id(0x231d, 0x0126, "", &[]), "hid:231d:0126");
        let taken = vec!["hid:231d:0126".to_string()];
        assert_eq!(device_id(0x231d, 0x0126, "", &taken), "hid:231d:0126#2");
        assert_eq!(device_id(0x231d, 0x0126, "SN1", &taken), "hid:231d:0126:SN1");
        assert_eq!(axis_kind(0x02, 0xBB), Some(AxisKind::Throttle));
        assert_eq!(axis_kind(0x01, 0x39), None, "a hat is not an axis");
    }

    #[test]
    fn a_stick_comes_before_pedals() {
        let pedals = pad_info(
            "hid:346e:1200".into(),
            "MOZA MRP Rudder Pedals".into(),
            &[AxisKind::Rx, AxisKind::Ry, AxisKind::Rz],
            &[],
            0,
        );
        let stick = pad_info(
            "hid:231d:0205".into(),
            "VKBsim Gladiator EVO L SEM".into(),
            &[AxisKind::X, AxisKind::Y, AxisKind::Z],
            &[1],
            0,
        );
        let throttle = pad_info("hid:1:1".into(), "Throttle".into(), &[AxisKind::Z], &[1], 0);
        let mut all = vec![pedals, throttle, stick];
        sticks_first(&mut all);
        assert_eq!(
            all.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            ["VKBsim Gladiator EVO L SEM", "MOZA MRP Rudder Pedals", "Throttle"]
        );
    }
}
