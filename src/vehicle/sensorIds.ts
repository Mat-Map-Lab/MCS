// ArduPilot's sensor device ids (the read-only *_ID / *_DEVID parameters): what each says (bus
// type, bus, address, chip), and every sensor the parameters list, for VEHICLE > Hardware ID.
// Also VEHICLE > Compass (describeCompass). The tables follow ArduPilot's DevTypes enums
// (AP_HAL/Device.h, AP_Compass_Backend.h, AP_InertialSensor_Backend.h, AP_Baro_Backend.h,
// AP_Airspeed_Backend.h); an id the tables lack shows its type number.
import { t } from "@lingui/core/macro";

/** ArduPilot device id: bus type (bits 0-2), bus (3-7), address (8-15), device type (16-23). */
export interface DeviceId {
  busType: number;
  bus: number;
  address: number;
  devType: number;
}

export function decodeDeviceId(id: number): DeviceId {
  const n = id >>> 0;
  return { busType: n & 7, bus: (n >>> 3) & 31, address: (n >>> 8) & 0xff, devType: (n >>> 16) & 0xff };
}

/** AP_HAL::Device::BusType. */
const BUS: Record<number, string> = {
  get 0() {
    return t({ message: "Unknown", context: "sensor bus type" });
  },
  1: "I2C",
  2: "SPI",
  3: "DroneCAN",
  4: "SITL",
  5: "MSP",
  get 6() {
    return t({ message: "Serial", context: "sensor bus type" });
  },
  7: "QSPI",
};
const DRONECAN = 3;
const SITL = 4;

export const busName = (busType: number) => BUS[busType] ?? t`bus type ${busType}`;

export const hex = (n: number, digits = 2) => `0x${n.toString(16).toUpperCase().padStart(digits, "0")}`;

export type SensorKind = "compass" | "accel" | "gyro" | "baro" | "airspeed";

const COMPASS: Record<number, string> = {
  0x01: "HMC5883 (old)",
  0x02: "LSM303D",
  0x04: "AK8963",
  0x05: "BMM150",
  0x06: "LSM9DS1",
  0x07: "HMC5883",
  0x08: "LIS3MDL",
  0x09: "AK09916",
  0x0a: "IST8310",
  0x0b: "ICM20948",
  0x0c: "MMC3416",
  0x0d: "QMC5883L",
  0x0e: "MAG3110",
  0x0f: "SITL",
  0x10: "IST8308",
  0x11: "RM3100",
  0x12: "RM3100",
  0x13: "MMC5983",
  0x14: "AK09918",
  0x15: "AK09915",
  0x16: "QMC5883P",
  0x17: "BMM350",
  0x18: "IIS2MDC",
  0x1a: "AF9838",
  0x1b: "AK09940A",
};

/** Accelerometers and gyros share one table (most chips are both). */
const IMU: Record<number, string> = {
  0x09: "BMI160",
  0x10: "L3G4200D",
  0x11: "LSM303D",
  0x12: "BMA180",
  0x13: "MPU6000",
  0x16: "MPU9250",
  0x17: "IIS328DQ",
  0x18: "LSM9DS1",
  0x21: "MPU6000",
  0x22: "L3GD20",
  0x24: "MPU9250",
  0x25: "I3G4250D",
  0x26: "LSM9DS1",
  0x27: "ICM20789",
  0x28: "ICM20689",
  0x29: "BMI055",
  0x2a: "SITL",
  0x2b: "BMI088",
  0x2c: "ICM20948",
  0x2d: "ICM20648",
  0x2e: "ICM20649",
  0x2f: "ICM20602",
  0x30: "ICM20601",
  0x31: "ADIS1647x",
  0x32: "Serial IMU",
  0x33: "ICM40609",
  0x34: "ICM42688",
  0x35: "ICM42605",
  0x36: "ICM40605",
  0x37: "IIM42652",
  0x38: "BMI270",
  0x39: "BMI085",
  0x3a: "ICM42670",
  0x3b: "ICM45686",
  0x3c: "SCHA63T",
  0x3d: "IIM42653",
  0x3e: "LSM6DSV16X",
  0x3f: "ASM330",
  0x40: "ADIS16607",
  0x41: "SCH16T (ZeroOne FPGA)",
  0x42: "LSM6DSV32X",
  0x43: "LSM6DSK320X",
  0x44: "ICM56686",
};

const BARO: Record<number, string> = {
  0x01: "SITL",
  0x02: "BMP085",
  0x03: "BMP280",
  0x04: "BMP388",
  0x05: "DPS280",
  0x06: "DPS310",
  0x07: "FBM320",
  0x08: "ICM20789",
  0x09: "Keller LD",
  0x0a: "LPS2xH",
  0x0b: "MS5611",
  0x0c: "SPL06",
  0x0d: "DroneCAN",
  0x0e: "MSP",
  0x0f: "ICP101xx",
  0x10: "ICP201xx",
  0x11: "MS5607",
  0x12: "MS5837-30BA",
  0x13: "MS5637",
  0x14: "BMP390",
  0x15: "BMP581",
  0x16: "SPA06",
  0x17: "AUAV",
  0x18: "MS5837-02BA",
};

const AIRSPEED: Record<number, string> = {
  0x01: "SITL",
  0x02: "MS4525",
  0x03: "MS5525",
  0x04: "DLVR",
  0x05: "MSP",
  0x06: "SDP3x",
  0x07: "DroneCAN",
  0x08: "Analog",
  0x09: "NMEA",
  0x0a: "ASP5033",
  0x0b: "AUAV",
  0x0c: "Scripting",
};

const CHIPS: Record<SensorKind, Record<number, string>> = { compass: COMPASS, accel: IMU, gyro: IMU, baro: BARO, airspeed: AIRSPEED };

/** The chip an id names: "IST8310", "sensor 1" (a DroneCAN compass), "type 0x99" (not in the table). */
export function chipName(kind: SensorKind, id: number): string {
  const d = decodeDeviceId(id);
  // A DroneCAN compass's device type is its sensor number on the node, not a chip.
  const sensor = d.devType;
  if (d.busType === DRONECAN && kind === "compass") return sensor ? t`sensor ${sensor}` : "";
  const type = hex(d.devType);
  return CHIPS[kind][d.devType] ?? t`type ${type}`;
}

/** "IST8310 on I2C bus 1, address 0x0E", "DroneCAN node 125". */
export function describeDevice(kind: SensorKind, id: number): string {
  if (!id) return t({ message: "none", context: "no sensor" });
  const d = decodeDeviceId(id);
  const node = d.address;
  if (d.busType === DRONECAN) {
    const chip = chipName(kind, id);
    return chip && chip !== "DroneCAN" ? t`DroneCAN node ${node}, ${chip}` : t`DroneCAN node ${node}`;
  }
  if (d.busType === SITL) return t`SITL (simulated)`;
  const chip = chipName(kind, id);
  const bus = busName(d.busType);
  const busNumber = d.bus;
  if (d.busType === 1) {
    const address = hex(d.address);
    return t`${chip} on ${bus} bus ${busNumber}, address ${address}`;
  }
  return t`${chip} on ${bus} bus ${busNumber}`;
}

export const describeCompass = (id: number) => describeDevice("compass", id);

export interface HardwareRow {
  kind: SensorKind;
  /** "Compass 2", "Accelerometer 1". */
  sensor: string;
  param: string;
  id: number;
  /** Bus type: I2C, SPI, DroneCAN… */
  protocol: string;
  bus: number;
  /** I2C address or DroneCAN node; null where the bus has none. */
  address: number | null;
  chip: string;
  /** What else the parameters say: "Priority 1", "Priority 2: not found at the last boot". */
  note: string;
  /** A priority compass that wasn't found at the last boot. */
  missing?: boolean;
}

function sensorLabel(kind: SensorKind, n: number): string {
  switch (kind) {
    case "compass":
      return t`Compass ${n}`;
    case "accel":
      return t`Accelerometer ${n}`;
    case "gyro":
      return t`Gyro ${n}`;
    case "baro":
      return t`Barometer ${n}`;
    case "airspeed":
      return t`Airspeed ${n}`;
  }
}

/** Each sensor's id parameter, by kind, in instance order (ArduPilot: IMUs 4 and 5 are INS4_ / INS5_). */
const ID_PARAMS: [SensorKind, string[]][] = [
  ["compass", [1, 2, 3, 4, 5, 6, 7, 8].map((n) => (n === 1 ? "COMPASS_DEV_ID" : `COMPASS_DEV_ID${n}`))],
  ["accel", ["INS_ACC_ID", "INS_ACC2_ID", "INS_ACC3_ID", "INS4_ACC_ID", "INS5_ACC_ID"]],
  ["gyro", ["INS_GYR_ID", "INS_GYR2_ID", "INS_GYR3_ID", "INS4_GYR_ID", "INS5_GYR_ID"]],
  ["baro", ["BARO1_DEVID", "BARO2_DEVID", "BARO3_DEVID"]],
  ["airspeed", ["ARSPD_DEVID", "ARSPD2_DEVID"]],
];

function row(kind: SensorKind, n: number, param: string, id: number, note = ""): HardwareRow {
  const d = decodeDeviceId(id);
  return {
    kind,
    sensor: sensorLabel(kind, n),
    param,
    id,
    protocol: busName(d.busType),
    bus: d.bus,
    address: d.busType === 1 || d.busType === DRONECAN ? d.address : null,
    chip: d.busType === SITL ? "SITL" : chipName(kind, id),
    note,
  };
}

/** Every sensor the parameters list (ids that are 0 are empty slots and left out). Compasses
 *  carry their priority; a priority compass that wasn't found at boot gets a row of its own. */
export function hardwareRows(get: (name: string) => number | undefined): HardwareRow[] {
  const out: HardwareRow[] = [];
  const prio = [1, 2, 3].map((n) => get(`COMPASS_PRIO${n}_ID`) ?? 0);
  for (const [kind, params] of ID_PARAMS) {
    let n = 0;
    for (const param of params) {
      const id = get(param);
      if (!id) continue;
      n++;
      const p = kind === "compass" ? prio.indexOf(id) : -1;
      const priority = p + 1;
      out.push(row(kind, n, param, id, p >= 0 ? t`Priority ${priority}` : ""));
    }
    if (kind === "compass") {
      const found = new Set(out.filter((r) => r.kind === "compass").map((r) => r.id));
      prio.forEach((id, i) => {
        const priority = i + 1;
        if (id && !found.has(id))
          out.push({ ...row("compass", ++n, `COMPASS_PRIO${priority}_ID`, id, t`Priority ${priority}: not found at the last boot`), missing: true });
      });
    }
  }
  return out;
}

/** The rows as tab-separated text, for pasting into a forum post or a spreadsheet. */
export function hardwareText(rows: HardwareRow[]): string {
  const head = [t`Sensor`, t`Parameter`, t`Device ID`, t`Hex`, t`Protocol`, t({ message: "Bus", context: "sensor bus" }), t`Address`, t`Chip`, t`Note`];
  const lines = rows.map((r) => [
    r.sensor,
    r.param,
    String(r.id),
    hex(r.id, 6),
    r.protocol,
    String(r.bus),
    r.address === null ? "" : hex(r.address),
    r.chip,
    r.note,
  ]);
  return [head, ...lines].map((l) => l.join("\t")).join("\n");
}
