//! What ArduPilot's compass ids (COMPASS_DEV_IDn) say: chip, bus, address
//! (src/vehicle/sensorIds.ts).

/// By device type (AP_Compass_Backend.h).
use mcs_ui::tr;
const COMPASSES: [(u8, &str); 25] = [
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

/// "IST8310 on I2C bus 1, address 0x0E", "DroneCAN node 125".
pub fn describe_compass(id: u32) -> String {
    // Bus type (bits 0-2), bus (3-7), address (8-15), device type (16-23).
    let (kind, bus, address, device) = (id & 7, id >> 3 & 31, id >> 8 & 0xff, (id >> 16) as u8);
    let chip = || {
        let known = COMPASSES.iter().find(|c| c.0 == device);
        known.map_or_else(|| tr!("type {id}", id = format!("0x{device:02X}")), |c| c.1.to_string())
    };
    let name = match kind {
        0 => tr!("sensor bus type" => "Unknown"),
        1 => {
            return {
                let sensor = tr!("{chip} on {bus} bus {busNumber}", chip = chip(), bus = "I2C", busNumber = bus);
                tr!("{sensor}, address {address}", sensor, address = format!("0x{address:02X}"))
            };
        }
        2 => "SPI",
        // A DroneCAN compass's device type is its sensor number on the node, not a chip.
        3 if device == 0 => return tr!("DroneCAN node {node}", node = address),
        3 => return tr!("DroneCAN node {node}, {chip}", node = address, chip = tr!("sensor {sensor}", sensor = device)),
        4 => return tr!("SITL (simulated)").into(),
        5 => "MSP",
        6 => tr!("sensor bus type" => "Serial"),
        _ => "QSPI",
    };
    tr!("{chip} on {bus} bus {busNumber}", chip = chip(), bus = name, busNumber = bus)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_in_words() {
        assert_eq!(describe_compass(658945), "IST8310 on I2C bus 0, address 0x0E");
        assert_eq!(describe_compass(97539), "DroneCAN node 125, sensor 1");
        assert_eq!(describe_compass(131874), "LSM303D on SPI bus 4");
        assert_eq!(describe_compass(0x990000 | 2), "type 0x99 on SPI bus 0");
    }
}
