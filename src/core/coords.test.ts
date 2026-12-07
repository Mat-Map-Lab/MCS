import { describe, expect, it } from "vitest";
import { formatPosition, fromUtm, parseDms, parseMgrs, parsePosition, toDms, toMgrs, toUtm } from "./coords";

const distM = (a: { lat: number; lon: number }, b: { lat: number; lon: number }) => {
  const dLat = (a.lat - b.lat) * 111320;
  const dLon = (a.lon - b.lon) * 111320 * Math.cos((a.lat * Math.PI) / 180);
  return Math.hypot(dLat, dLon);
};

describe("UTM / MGRS", () => {
  // Expected values from Snyder's independent series (USGS Professional Paper 1395, eqs 8-9 to
  // 8-15), which agrees with Krüger's to the centimeter this close to the central meridian.
  it.each([
    [40.748433, -73.985656, 18, "T", 585632.081, 4511326.154, "18T WL 85632 11326"],
    [-33.8568, 151.2153, 56, "H", 334900.57, 6252288.753, "56H LH 34900 52288"],
    [60, 5, 32, "V", 276979.926, 6658157.203, "32V KM 76979 58157"],
    [41.8594, -87.6085, 16, "T", 449494.589, 4634344.729, "16T DM 49494 34344"],
  ])("converts %f, %f", (lat, lon, zone, band, e, n, mgrs) => {
    const u = toUtm(lat, lon)!;
    expect(u.zone).toBe(zone);
    expect(u.band).toBe(band);
    expect(u.easting).toBeCloseTo(e, 1);
    expect(u.northing).toBeCloseTo(n, 1);
    expect(toMgrs(lat, lon)).toBe(mgrs);
    expect(formatPosition(lat, lon, 7, "utm")).toBe(`${zone}${band} ${Math.floor(e)} ${Math.floor(n)}`);
  });

  it("uses the Norway and Svalbard zones", () => {
    expect(toUtm(60, 5)!.zone).toBe(32);
    expect(toUtm(60, 2)!.zone).toBe(31);
    expect(toUtm(78, 15)!.zone).toBe(33);
    expect(toUtm(78, 22)!.zone).toBe(35);
  });

  it("round-trips everywhere UTM reaches, both hemispheres", () => {
    for (const lat of [-79.9, -45.3, -33.8568, -0.0001, 0, 0.5, 23.4, 41.8594, 63.9, 71.9, 83.9]) {
      for (const lon of [-179.99, -87.6085, -3.1, 0, 4.9, 15.2, 151.2153, 179.99]) {
        const u = toUtm(lat, lon)!;
        const back = fromUtm(u.zone, u.band >= "N", u.easting, u.northing);
        expect(distM(back, { lat, lon }), `${lat}, ${lon}`).toBeLessThan(0.001);
        const g = parseMgrs(toMgrs(lat, lon)!)!;
        expect(distM(g, { lat, lon }), `MGRS ${lat}, ${lon}`).toBeLessThan(1.5);
      }
    }
  });

  it("reads a typed position in any format", () => {
    const here = { lat: 41.8594, lon: -87.6085 };
    for (const text of [
      "41.8594, -87.6085", "41.8594 -87.6085",
      formatPosition(here.lat, here.lon, 7, "utm"), "16t 449494mE 4634344mN",
      formatPosition(here.lat, here.lon, 7, "mgrs"), "16TDM4949434344",
    ]) {
      expect(distM(parsePosition(text)!, here), text).toBeLessThan(1.5);
    }
    expect(parsePosition("-33.8568, 151.2153")).toEqual({ lat: -33.8568, lon: 151.2153 });
    expect(distM(parsePosition("56H 334900 6252288")!, { lat: -33.8568, lon: 151.2153 })).toBeLessThan(1.5);
    expect(parsePosition("16T 449494 4634344", "mgrs")).toBeNull();
    expect(parsePosition("16TDM4949434344", "utm")).toBeNull();
    expect(parsePosition("41.8594, -87.6085", "utm")).toBeNull();
    expect(parsePosition("41.8594, -87.6085", "dd")).toEqual(here);
    for (const bad of ["", "91, 10", "16T 449494", "16T 50 4634344", "hello"]) expect(parsePosition(bad), bad).toBeNull();
  });

  it("falls back to degrees past UTM's range and rejects bad MGRS", () => {
    expect(toUtm(84.5, 10)).toBeNull();
    expect(toMgrs(-81, 10)).toBeNull();
    expect(formatPosition(85, 10, 4, "mgrs")).toBe("85.0000, 10.0000");
    expect(parseMgrs("18T WL 8562 113")).toBeNull();
    expect(parseMgrs("61T WL")).toBeNull();
    expect(parseMgrs("18TWI1234")).toBeNull();
  });
});

describe("degrees, minutes, seconds", () => {
  it("formats with the hemisphere letters and carries rounding", () => {
    expect(toDms(41.8594, -87.6085)).toBe(`41°51'33.840"N 87°36'30.600"W`);
    expect(toDms(-33.8568, 151.2153, 4)).toBe(`33°51'24"S 151°12'55"E`);
    expect(toDms(0, 0)).toBe(`0°00'00.000"N 0°00'00.000"E`);
    expect(toDms(-0.0000001, 10, 4)).toBe(`0°00'00"N 10°00'00"E`); // rounds to zero: no "S"
    expect(toDms(10.9999999, 20, 5)).toBe(`11°00'00.0"N 20°00'00.0"E`); // 59.99964" → next degree
    expect(formatPosition(41.8594, -87.6085, 6, "dms")).toBe(`41°51'33.84"N 87°36'30.60"W`);
    expect(formatPosition(85, 10, 4, "dms")).toBe(`85°00'00"N 10°00'00"E`); // no UTM limit
  });

  it("round-trips", () => {
    for (const lat of [-89.9, -33.8568, -0.0001, 0, 41.8594, 89.9999]) {
      for (const lon of [-179.99, -87.6085, 0, 0.00005, 151.2153, 180]) {
        const back = parseDms(toDms(lat, lon))!;
        expect(distM(back, { lat, lon }), `${lat}, ${lon}`).toBeLessThan(0.05);
      }
    }
  });

  it("reads the usual ways of typing it", () => {
    const here = { lat: 41.8594, lon: -87.6085 };
    for (const text of [
      `41°51'33.84"N 87°36'30.6"W`, `41°51′33.84″N, 87°36′30.6″W`, `N41 51 33.84 W87 36 30.6`,
      `87°36'30.6"W 41°51'33.84"N`, `41 51 33.84 n 87 36 30.6 w`, `41 51.564 N 87 36.51 W`,
      `41 51 33.84, -87 36 30.6`, `41°51.564', -87°36.51'`,
    ]) {
      expect(distM(parseDms(text)!, here), text).toBeLessThan(0.05);
      expect(distM(parsePosition(text, "dms")!, here), text).toBeLessThan(0.05);
      expect(distM(parsePosition(text)!, here), text).toBeLessThan(0.05);
    }
    for (const bad of [
      "", "hello", `41°51'33"N 41°51'33"N`, `41°51'33"E 87°36'30"W`, `41°61'33"N 87°36'30"W`,
      `41°51'60"N 87°36'30"W`, `41.5°51'33"N 87°36'30"W`, `-41°51'33"N 87°36'30"W`, `41°51'33"N 87°36'30"`,
      "41 51 33 87 36", "1 2 3 4 5 6 7 8", "16T 449494 4634344",
    ]) expect(parseDms(bad), bad).toBeNull();
    expect(parsePosition(`91°00'00"N 10°00'00"E`, "dms")).toBeNull();
    expect(parsePosition(`41°51'33.84"N 87°36'30.6"W`, "utm")).toBeNull();
  });
});
