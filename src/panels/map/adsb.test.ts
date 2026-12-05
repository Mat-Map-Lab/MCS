// ADS-B traffic on the Flight Map: the saved choices made safe, which aircraft the filters let
// through (range, altitude, type, age), the alert colour, and the hover box in the user's units.
import { describe, expect, it } from "vitest";
import type { AdsbAircraft } from "../../core/types";
import { setSetting } from "../../core/settings";
import { vehicle } from "../../test/harness";
import { DEFAULT_ADSB, type AdsbSettings, adsbIconSvg, cleanAdsb, countByGroup, filterTraffic, groupOf, labelText, tipRows } from "./adsb";

/** An aircraft 0.01° north of the test vehicle (41.87, -87.61, 200 m AMSL): ~1.1 km away. */
const aircraft = (over: Partial<AdsbAircraft> = {}): AdsbAircraft => ({
  icao: 0xa46d4e, callsign: "UAL1523", squawk: 1200, lat: 41.88, lon: -87.61, altitude: 1000, altitudeKind: "geometric",
  heading: 270, speed: 100, vspeed: -2.5, category: "large", simulated: false, age: 1, reporter: 1,
  ...over,
});

const settings = (over: Partial<AdsbSettings> = {}): AdsbSettings => ({ ...DEFAULT_ADSB, ...over });
const shown = (list: AdsbAircraft[], s: AdsbSettings, v = vehicle()) => filterTraffic(list, v, s).map((x) => x.a.icao);

describe("ADS-B choices", () => {
  it("fills in defaults and drops values of the wrong kind", () => {
    expect(cleanAdsb(undefined)).toEqual(DEFAULT_ADSB);
    expect(cleanAdsb({ show: false, icon: "rocket", size: 9, color: "red", alertColor: "#00ff00", maxRange: -5, groups: { uav: false, bogus: false } }))
      .toEqual({ ...DEFAULT_ADSB, show: false, size: 2, alertColor: "#00ff00", groups: { uav: false } });
    expect(cleanAdsb({ maxRange: 5000, altFilter: "band", hideAfter: 600 })).toMatchObject({ maxRange: 5000, altFilter: "band", hideAfter: 60 });
  });

  it("every emitter category belongs to a type group", () => {
    const all: AdsbAircraft["category"][] = [
      "unknown", "light", "small", "large", "highVortexLarge", "heavy", "highlyManeuverable", "rotorcraft", "glider",
      "lighterThanAir", "parachute", "ultraLight", "uav", "space", "emergencySurface", "serviceSurface", "pointObstacle",
    ];
    expect(all.map(groupOf)).not.toContain(undefined);
    expect([groupOf("heavy"), groupOf("rotorcraft"), groupOf("parachute"), groupOf("pointObstacle")]).toEqual(["airliner", "rotorcraft", "glider", "ground"]);
    expect(countByGroup([aircraft(), aircraft({ icao: 2, category: "heavy" }), aircraft({ icao: 3, category: "uav" })]))
      .toEqual(new Map([["airliner", 2], ["uav", 1]]));
  });
});

describe("which aircraft are shown", () => {
  const near = aircraft({ icao: 1 }); // ~1.1 km, 800 m above the vehicle
  const far = aircraft({ icao: 2, lat: 42.07 }); // ~22 km
  const low = aircraft({ icao: 3, lat: 41.875, altitude: 300 }); // ~0.56 km, 100 m above

  it("all of them by default, nearest first", () => {
    const list = filterTraffic([far, near, low], vehicle(), settings());
    expect(list.map((x) => x.a.icao)).toEqual([3, 1, 2]);
    expect(list[1].dist).toBeCloseTo(1112, -1);
    expect(list[1].relAlt).toBe(800);
  });

  it("only within the range of the selected vehicle", () => {
    expect(shown([far, near, low], settings({ maxRange: 5000 }))).toEqual([3, 1]);
  });

  it("only within an altitude band, or within ± of the vehicle; no altitude = shown", () => {
    const unknownAlt = aircraft({ icao: 4, altitude: null });
    expect(shown([near, low, unknownAlt], settings({ altFilter: "band", altMin: 500, altMax: 2000 }))).toEqual([1, 4]);
    expect(shown([near, low, unknownAlt], settings({ altFilter: "relative", altRel: 200 }))).toEqual([3, 4]);
  });

  it("filters that need the vehicle let everything through while it has no position", () => {
    const lost = vehicle({ hasPosition: false });
    expect(shown([far, near], settings({ maxRange: 5000, altFilter: "relative", altRel: 10 }), lost)).toEqual([2, 1]);
    expect(filterTraffic([near], null, settings())[0]).toMatchObject({ dist: null, relAlt: null, alert: false });
  });

  it("only the types ticked, and not those unheard for longer than chosen", () => {
    const heli = aircraft({ icao: 5, category: "rotorcraft" });
    const old = aircraft({ icao: 6, age: 31 });
    expect(shown([near, heli, old], settings({ groups: { rotorcraft: false } }))).toEqual([1]);
    expect(shown([near, heli, old], settings({ hideAfter: 45 })).sort()).toEqual([1, 5, 6]);
  });

  it("alerts on aircraft close in distance and height, and on emergency squawks", () => {
    const s = settings({ alertDist: 1000, alertHeight: 150 });
    const alert = (a: AdsbAircraft) => filterTraffic([a], vehicle(), s)[0].alert;
    expect(alert(low)).toBe(true); // 560 m, 100 m above
    expect(alert(near)).toBe(false); // too far
    expect(alert(aircraft({ lat: 41.875, altitude: 600 }))).toBe(false); // close but 400 m above
    expect(alert(aircraft({ lat: 41.875, altitude: null }))).toBe(true); // close, height unknown
    expect(alert(aircraft({ lat: 42.07, squawk: 7700 }))).toBe(true);
  });
});

describe("what the map writes", () => {
  it("the hover box, like Mission Planner's, in the units chosen", () => {
    setSetting("units.v2", { speed: "kts", alt: "ft", dist: "nm", short: "m", vspeed: "ft/min" });
    const [s] = filterTraffic([aircraft({ squawk: 7700, simulated: true, age: 4.4 })], vehicle(), settings());
    expect(Object.fromEntries(tipRows(s))).toEqual({
      ICAO: "A46D4E",
      Callsign: "UAL1523",
      Type: "Large",
      Squawk: "7700 (emergency)",
      Alt: "3281 ft GNSS",
      Speed: "194 kts",
      VSpeed: "-492 ft/min",
      Heading: "270°",
      Distance: "0.60 nm",
      "Rel. alt": "+2625 ft",
      "Last heard": "4 s ago",
      "": "Simulated",
    });
    const blank = filterTraffic([aircraft({ icao: 0x00ab, callsign: null, squawk: null, altitude: null, heading: null, speed: null, vspeed: null })], null, settings())[0];
    expect(tipRows(blank)).toEqual([
      ["ICAO", "0000AB"], ["Callsign", "—"], ["Type", "Large"], ["Squawk", "—"], ["Alt", "—"], ["Speed", "—"], ["VSpeed", "—"], ["Heading", "—"],
    ]);
  });

  it("labels: none, callsign (else the ICAO address), callsign and altitude", () => {
    setSetting("units.v2", { speed: "m/s", alt: "m", dist: "m", short: "m", vspeed: "m/s" });
    const [s] = filterTraffic([aircraft()], null, settings());
    const [anon] = filterTraffic([aircraft({ callsign: null })], null, settings());
    expect(labelText(s, settings({ label: "none" }))).toBe("");
    expect(labelText(anon, settings({ label: "callsign" }))).toBe("A46D4E");
    expect(labelText(s, settings({ label: "callsignAlt" }))).toBe("UAL1523\n1000 m");
  });

  it("icons by type turn with the heading, except balloons and ground vehicles", () => {
    expect(adsbIconSvg("type", "rotorcraft", "#ff8c00", 30)).toMatchObject({ turns: true });
    expect(adsbIconSvg("type", "lighterThanAir", "#ff8c00", 30)).toMatchObject({ turns: false });
    expect(adsbIconSvg("type", "emergencySurface", "#ff8c00", 30)).toMatchObject({ turns: false });
    expect(adsbIconSvg("dot", "heavy", "#ff8c00", 30)).toMatchObject({ turns: false });
    expect(adsbIconSvg("arrow", "balloon" as never, "#123456", 45).svg).toContain('width="45"');
    expect(adsbIconSvg("plane", "uav", "#123456", 30).svg).toContain("color:#123456");
  });
});
