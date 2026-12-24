// RealFlight's flying sites that are real places (SIMULATE's Flying site list): where the simulated
// vehicle starts, so MCS's map shows the field RealFlight is flying at (issue #249).
//
// What each value does with RealFlight's physics (ArduPilot's libraries/SITL/SIM_FlightAxis.cpp,
// Plane-4.6.3): the aircraft's first position from RealFlight, and its position at every RealFlight
// reset, become the start position and altitude given here. RealFlight's own coordinates are never
// used, so a site is right when this is the spot where RealFlight puts the aircraft down. Its
// attitude comes from RealFlight, turned about the vertical by MCS's relay so the aircraft faces
// `heading` at RealFlight's start (crates/mcs-vehicle/src/flightaxis_relay.rs): a site's heading is
// the way RealFlight's aircraft faces there, not just the runway's line (the two ends are 180° apart).
//
// Where the numbers come from: runway ends from OpenStreetMap (© OpenStreetMap contributors),
// checked against USGS aerial imagery (basemap.nationalmap.gov, USGSImageryOnly); the ground
// altitude there from the USGS Elevation Point Query Service (epqs.nationalmap.gov). The start is the
// middle of the runway, the heading its true bearing. Superstition Field is where RealFlight Evolution
// puts the aircraft and the way it faces (read in RealFlight, December 2026); the others are not yet
// compared with RealFlight, and their heading may be the runway's other end.
import type { SimOptions } from "./simOptions";

export interface FlyingSite {
  id: string;
  /** RealFlight's name for it: not translated, it is looked up in RealFlight's airport list. */
  name: string;
  lat: number;
  lon: number;
  /** Ground altitude, m AMSL. */
  alt: number;
  /** Degrees true, along the runway. */
  heading: number;
}

export const FLYING_SITES: readonly FlyingSite[] = [
  // Monticello, Illinois: home of the Monticello Model Masters, as RealFlight's page says
  // (https://realflight.com/index.php?moreinfo=flying-sites). Runway: OSM way 283593641.
  { id: "eli", name: "Eli Field", lat: 40.059376, lon: -88.551344, alt: 206.1, heading: 43 },
  // Superstition Airpark of the Arizona Model Aviators, Usery Mountain Regional Park, by Apache
  // Junction, Arizona. Runway: OSM way 710137007. Start and heading: RealFlight Evolution's (facing
  // down the runway to the west-southwest), about 13 m from the runway's middle.
  { id: "superstition", name: "Superstition Field", lat: 33.4430217, lon: -111.5888472, alt: 520.7, heading: 254 },
  // Morgan Hill, California (https://www.sccmas.org). Runway: OSM way 608471911.
  { id: "skypark", name: "Santa Clara County Model Aircraft Skypark", lat: 37.173023, lon: -121.681603, alt: 102.6, heading: 136 },
  // Woodruff, South Carolina (SC00). The main line is a mown box on runway 03/21 (OSM way 258138267),
  // the one by the hangar and north gazebo on Triple Tree's own map
  // (https://tta.aero/wp-content/uploads/2024/02/2024-Premium-Camping-Map.pdf); the box's middle was
  // measured on the USGS imagery.
  { id: "tripleTree", name: "Triple Tree Main Flight Line", lat: 34.675012, lon: -81.995592, alt: 187.7, heading: 27 },
  // Dayton, Ohio: the old Wright Field runway behind the National Museum of the U.S. Air Force, where
  // the museum holds its giant scale RC show (OSM way 109385442). It is 2.2 km long: where on
  // it RealFlight starts is the least certain of the five.
  { id: "usafMuseum", name: "USAF Museum", lat: 39.773793, lon: -84.108337, alt: 243.1, heading: 274 },
];

type Start = Pick<SimOptions, "homeLat" | "homeLon" | "homeAlt" | "heading">;

/** The options that start the vehicle at `site`. */
export const siteStart = (site: FlyingSite): Start => ({ homeLat: site.lat, homeLon: site.lon, homeAlt: site.alt, heading: site.heading });

/** The site these options start at, or null when any of its values was changed (by hand, or by
 *  moving the start flag): never stored, so it can't disagree with them. */
export function siteOf(o: Start): FlyingSite | null {
  // About 0.1 m; the altitude may have been typed in feet and converted back.
  const same = (a: number, b: number, by: number) => Math.abs(a - b) <= by;
  return (
    FLYING_SITES.find(
      (s) => same(o.homeLat, s.lat, 1e-6) && same(o.homeLon, s.lon, 1e-6) && o.homeAlt !== null && same(o.homeAlt, s.alt, 0.05) && o.heading === s.heading,
    ) ?? null
  );
}
