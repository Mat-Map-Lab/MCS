import { describe, expect, it } from "vitest";
import { formatPosition, fromUtm, parseMgrs, parsePosition, toMgrs, toUtm } from "./coords";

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
