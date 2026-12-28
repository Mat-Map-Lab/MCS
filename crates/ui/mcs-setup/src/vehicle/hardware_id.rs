//! VEHICLE > Hardware ID (src/vehicle/HardwareId.tsx, sensorIds.ts): the sensors the autopilot found,
//! from its device id parameters. The chips follow ArduPilot's DevTypes enums (AP_HAL/Device.h,
//! AP_Compass_Backend.h, AP_InertialSensor_Backend.h, AP_Baro_Backend.h, AP_Airspeed_Backend.h).

use egui::{self, RichText, Ui};
use mcs_ui::tr;

use super::kit::{self, Writes};
use super::status::Get;
use mcs_pages::setup_screen::{Body, Cx};
use mcs_ui::theme;
use mcs_ui::toast;

const COMPASS: &[(u8, &str)] = &[
    (0x01, "HMC5883 (old)"),
    (0x02, "LSM303D"),
    (0x04, "AK8963"),
    (0x05, "BMM150"),
    (0x06, "LSM9DS1"),
    (0x07, "HMC5883"),
    (0x08, "LIS3MDL"),
    (0x09, "AK09916"),
    (0x0a, "IST8310"),
    (0x0b, "ICM20948"),
    (0x0c, "MMC3416"),
    (0x0d, "QMC5883L"),
    (0x0e, "MAG3110"),
    (0x0f, "SITL"),
    (0x10, "IST8308"),
    (0x11, "RM3100"),
    (0x12, "RM3100"),
    (0x13, "MMC5983"),
    (0x14, "AK09918"),
    (0x15, "AK09915"),
    (0x16, "QMC5883P"),
    (0x17, "BMM350"),
    (0x18, "IIS2MDC"),
    (0x1a, "AF9838"),
    (0x1b, "AK09940A"),
];

const IMU: &[(u8, &str)] = &[
    (0x09, "BMI160"),
    (0x10, "L3G4200D"),
    (0x11, "LSM303D"),
    (0x12, "BMA180"),
    (0x13, "MPU6000"),
    (0x16, "MPU9250"),
    (0x17, "IIS328DQ"),
    (0x18, "LSM9DS1"),
    (0x21, "MPU6000"),
    (0x22, "L3GD20"),
    (0x24, "MPU9250"),
    (0x25, "I3G4250D"),
    (0x26, "LSM9DS1"),
    (0x27, "ICM20789"),
    (0x28, "ICM20689"),
    (0x29, "BMI055"),
    (0x2a, "SITL"),
    (0x2b, "BMI088"),
    (0x2c, "ICM20948"),
    (0x2d, "ICM20648"),
    (0x2e, "ICM20649"),
    (0x2f, "ICM20602"),
    (0x30, "ICM20601"),
    (0x31, "ADIS1647x"),
    (0x32, "Serial IMU"),
    (0x33, "ICM40609"),
    (0x34, "ICM42688"),
    (0x35, "ICM42605"),
    (0x36, "ICM40605"),
    (0x37, "IIM42652"),
    (0x38, "BMI270"),
    (0x39, "BMI085"),
    (0x3a, "ICM42670"),
    (0x3b, "ICM45686"),
    (0x3c, "SCHA63T"),
    (0x3d, "IIM42653"),
    (0x3e, "LSM6DSV16X"),
    (0x3f, "ASM330"),
    (0x40, "ADIS16607"),
    (0x41, "SCH16T (ZeroOne FPGA)"),
    (0x42, "LSM6DSV32X"),
    (0x43, "LSM6DSK320X"),
    (0x44, "ICM56686"),
];

const BARO: &[(u8, &str)] = &[
    (0x01, "SITL"),
    (0x02, "BMP085"),
    (0x03, "BMP280"),
    (0x04, "BMP388"),
    (0x05, "DPS280"),
    (0x06, "DPS310"),
    (0x07, "FBM320"),
    (0x08, "ICM20789"),
    (0x09, "Keller LD"),
    (0x0a, "LPS2xH"),
    (0x0b, "MS5611"),
    (0x0c, "SPL06"),
    (0x0d, "DroneCAN"),
    (0x0e, "MSP"),
    (0x0f, "ICP101xx"),
    (0x10, "ICP201xx"),
    (0x11, "MS5607"),
    (0x12, "MS5837-30BA"),
    (0x13, "MS5637"),
    (0x14, "BMP390"),
    (0x15, "BMP581"),
    (0x16, "SPA06"),
    (0x17, "AUAV"),
    (0x18, "MS5837-02BA"),
];

const AIRSPEED: &[(u8, &str)] = &[
    (0x01, "SITL"),
    (0x02, "MS4525"),
    (0x03, "MS5525"),
    (0x04, "DLVR"),
    (0x05, "MSP"),
    (0x06, "SDP3x"),
    (0x07, "DroneCAN"),
    (0x08, "Analog"),
    (0x09, "NMEA"),
    (0x0a, "ASP5033"),
    (0x0b, "AUAV"),
    (0x0c, "Scripting"),
];

/// An ArduPilot device id: bus type (bits 0-2), bus (3-7), address (8-15), device type (16-23).
struct Device {
    bus_type: u8,
    bus: u8,
    address: u8,
    kind: u8,
}

const I2C: u8 = 1;
const DRONECAN: u8 = 3;
const SITL: u8 = 4;

fn decode(id: u32) -> Device {
    let [low, address, kind, _] = id.to_le_bytes();
    Device {
        bus_type: low & 7,
        bus: low >> 3,
        address,
        kind,
    }
}

/// AP_HAL::Device::BusType.
fn bus_name(kind: u8) -> &'static str {
    match kind & 7 {
        1 => "I2C",
        2 => "SPI",
        3 => "DroneCAN",
        4 => "SITL",
        5 => "MSP",
        6 => tr!("sensor bus type" => "Serial"),
        7 => "QSPI",
        _ => tr!("sensor bus type" => "Unknown"),
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Sensor {
    Compass,
    Accelerometer,
    Gyro,
    Barometer,
    Airspeed,
}

fn chip(kind: Sensor, d: &Device) -> String {
    // A DroneCAN compass's type is its number on the node, not a chip.
    if d.bus_type == DRONECAN && kind == Sensor::Compass {
        return if d.kind == 0 {
            String::new()
        } else {
            tr!("sensor {sensor}", sensor = d.kind)
        };
    }
    let table = match kind {
        Sensor::Compass => COMPASS,
        Sensor::Accelerometer | Sensor::Gyro => IMU,
        Sensor::Barometer => BARO,
        Sensor::Airspeed => AIRSPEED,
    };
    let known = table.iter().find(|c| c.0 == d.kind);
    known.map_or_else(|| tr!("type {id}", id = format!("0x{:02X}", d.kind)), |c| c.1.into())
}

/// "IST8310 on I2C bus 1, address 0x0E", "DroneCAN node 125".
#[allow(dead_code, reason = "for the Compass page")]
pub fn describe(kind: Sensor, id: u32) -> String {
    if id == 0 {
        return tr!("no sensor" => "none").into();
    }
    let d = decode(id);
    let chip = chip(kind, &d);
    let bus = tr!("{chip} on {bus} bus {busNumber}", chip, bus = bus_name(d.bus_type), busNumber = d.bus);
    match d.bus_type {
        SITL => tr!("SITL (simulated)").into(),
        DRONECAN if chip.is_empty() || chip == "DroneCAN" => tr!("DroneCAN node {node}", node = d.address),
        DRONECAN => tr!("DroneCAN node {node}, {chip}", node = d.address, chip),
        I2C => tr!("{sensor}, address {address}", sensor = bus, address = format!("0x{:02X}", d.address)),
        _ => bus,
    }
}

struct Row {
    /// "Compass 2".
    sensor: String,
    param: String,
    id: u32,
    protocol: &'static str,
    bus: u8,
    /// On I2C, or a DroneCAN node.
    address: Option<u8>,
    chip: String,
    note: String,
    /// A compass with a priority that wasn't found at the last boot.
    missing: bool,
}

fn row(kind: Sensor, n: usize, param: &str, id: u32) -> Row {
    let d = decode(id);
    let name = match kind {
        Sensor::Compass => tr!("Compass"),
        Sensor::Accelerometer => tr!("Accelerometer"),
        Sensor::Gyro => tr!("Gyro"),
        Sensor::Barometer => tr!("Barometer"),
        Sensor::Airspeed => tr!("Airspeed"),
    };
    Row {
        sensor: format!("{name} {n}"),
        param: param.into(),
        id,
        protocol: bus_name(d.bus_type),
        bus: d.bus,
        address: [I2C, DRONECAN].contains(&d.bus_type).then_some(d.address),
        chip: if d.bus_type == SITL { "SITL".into() } else { chip(kind, &d) },
        note: String::new(),
        missing: false,
    }
}

/// Every sensor the parameters name; empty slots are left out.
fn rows(get: Get) -> Vec<Row> {
    let id = |n: &str| get(n).map_or(0, |v| v as u32);
    let priority = [1, 2, 3].map(|n| id(&format!("COMPASS_PRIO{n}_ID")));
    let compasses: Vec<_> = (1..=8)
        .map(|n| if n == 1 { "COMPASS_DEV_ID".into() } else { format!("COMPASS_DEV_ID{n}") })
        .collect();
    let names = |all: &[&str]| all.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let mut out = Vec::new();
    for (kind, params) in [
        (Sensor::Compass, compasses),
        (
            Sensor::Accelerometer,
            names(&["INS_ACC_ID", "INS_ACC2_ID", "INS_ACC3_ID", "INS4_ACC_ID", "INS5_ACC_ID"]),
        ),
        (Sensor::Gyro, names(&["INS_GYR_ID", "INS_GYR2_ID", "INS_GYR3_ID", "INS4_GYR_ID", "INS5_GYR_ID"])),
        (Sensor::Barometer, names(&["BARO1_DEVID", "BARO2_DEVID", "BARO3_DEVID"])),
        (Sensor::Airspeed, names(&["ARSPD_DEVID", "ARSPD2_DEVID"])),
    ] {
        let mut found = Vec::new();
        for (param, x) in params.iter().map(|p| (p, id(p))).filter(|x| x.1 != 0) {
            found.push(x);
            let mut r = row(kind, found.len(), param, x);
            if let Some(i) = priority.iter().position(|p| *p == x).filter(|_| kind == Sensor::Compass) {
                r.note = tr!("Priority {priority}", priority = i + 1);
            }
            out.push(r);
        }
        let lost = priority
            .iter()
            .enumerate()
            .filter(|(_, x)| kind == Sensor::Compass && **x != 0 && !found.contains(x));
        for (more, (i, x)) in lost.enumerate() {
            let mut r = row(kind, found.len() + more + 1, &format!("COMPASS_PRIO{}_ID", i + 1), *x);
            r.note = tr!("Priority {priority}: not found at the last boot", priority = i + 1);
            r.missing = true;
            out.push(r);
        }
    }
    out
}

/// For a forum post or a spreadsheet.
fn text(rows: &[Row]) -> String {
    let mut out = "Sensor\tParameter\tDevice ID\tHex\tProtocol\tBus\tAddress\tChip\tNote".to_string();
    for r in rows {
        let address = r.address.map_or(String::new(), |a| format!("0x{a:02X}"));
        let line = [
            &r.sensor,
            &r.param,
            &r.id.to_string(),
            &format!("0x{:06X}", r.id),
            r.protocol,
            &r.bus.to_string(),
            &address,
            &r.chip,
            &r.note,
        ];
        out += "\n";
        out += &line.map(|s: &str| s).join("\t");
    }
    out
}

#[derive(Default)]
pub struct HardwareId;

impl Body for HardwareId {
    fn scrolls(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        if kit::px4_note(ui, cx, tr!("Hardware ID")) {
            return;
        }
        let rows = rows(&|n| cx.p.param(n).map(|p| p.value));
        kit::bar(ui, cx, tr!("sensors"), Writes::Never, |ui| {
            let r = ui.add_enabled(!rows.is_empty(), egui::Button::new(tr!("Copy table")));
            let hint = tr!("Copy the table as tab-separated text, for a forum post or a spreadsheet");
            if r.on_hover_text(hint).clicked() {
                ui.ctx().copy_text(text(&rows));
                toast::info(ui.ctx(), tr!("Hardware ids copied (tab-separated)"));
            }
        });
        kit::scroll(ui, |ui| {
            if rows.is_empty() {
                ui.weak(if cx.p.list.params.is_empty() {
                    tr!("Read the parameters to see the sensors.")
                } else {
                    tr!("No sensor ids in the parameters (COMPASS_DEV_ID, INS_ACC_ID, BARO1_DEVID…).")
                });
                return;
            }
            kit::section(ui, tr!("Sensors found at the last boot"), |ui| {
                kit::help(
                    ui,
                    tr!("From the autopilot's device id parameters (read-only). Address is the I2C address, or the node id on DroneCAN."),
                );
                table(ui, &rows);
            });
        });
    }
}

fn table(ui: &mut Ui, rows: &[Row]) {
    let t = theme::of(ui.ctx());
    ui.style_mut().override_font_id = Some(egui::FontId::proportional(12.0));
    egui::ScrollArea::horizontal().show(ui, |ui| {
        egui::Grid::new("sensors").num_columns(8).spacing([20.0, 8.0]).show(ui, |ui| {
            for name in [
                tr!("Sensor"),
                tr!("Chip"),
                tr!("Protocol"),
                tr!("sensor bus" => "Bus"),
                tr!("Address"),
                tr!("Device ID"),
                tr!("Parameter"),
                "",
            ] {
                ui.label(RichText::new(name).font(theme::semibold(12.0)).color(t.text_muted));
            }
            ui.end_row();
            for r in rows {
                let top = ui.cursor().top() - 4.0;
                ui.painter().hline(ui.max_rect().x_range(), top, egui::Stroke::new(1.0, t.row_line));
                ui.label(&r.sensor);
                ui.label(&r.chip);
                ui.label(r.protocol);
                ui.label(r.bus.to_string());
                match r.address {
                    None => ui.weak("–"),
                    Some(a) if r.protocol == "DroneCAN" => ui.label(tr!("node {node}", node = a)),
                    Some(a) => ui.label(format!("0x{a:02X}")),
                };
                ui.label(format!("{} (0x{:06X})", r.id, r.id));
                ui.weak(&r.param);
                ui.colored_label(if r.missing { t.warn } else { t.text_muted }, &r.note);
                ui.end_row();
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_says_chip_bus_and_address() {
        // IST8310 on I2C bus 1 at 0x0E; ICM42688 on SPI bus 4.
        assert_eq!(describe(Sensor::Compass, 0x0a_0e_09), "IST8310 on I2C bus 1, address 0x0E");
        assert_eq!(describe(Sensor::Gyro, 0x34_00_22), "ICM42688 on SPI bus 4");
        assert_eq!(describe(Sensor::Compass, 0x01_7d_03), "DroneCAN node 125, sensor 1");
        assert_eq!(describe(Sensor::Barometer, 0x0d_7d_03), "DroneCAN node 125");
        assert_eq!(describe(Sensor::Barometer, 0x99_76_09), "type 0x99 on I2C bus 1, address 0x76");
    }

    #[test]
    fn a_compass_lost_since_it_got_its_priority() {
        let get = |n: &str| match n {
            "COMPASS_DEV_ID" | "COMPASS_PRIO2_ID" => Some(658_953.0),
            "COMPASS_PRIO1_ID" => Some(97_539.0),
            _ => None,
        };
        let rows = rows(&get);
        let shown: Vec<_> = rows.iter().map(|r| (r.sensor.as_str(), r.note.as_str(), r.missing)).collect();
        assert_eq!(
            shown,
            [
                ("Compass 1", "Priority 2", false),
                ("Compass 2", "Priority 1: not found at the last boot", true)
            ]
        );
        assert_eq!(text(&rows).lines().count(), 3);
    }
}
