// ADS-B traffic on the Flight Map: the user's choices (LAYOUT > ADS-B traffic, setting
// `adsb.display.v1`), which aircraft they let through, and the icons. Framework-free: the map
// overlay (adsbOverlay.ts) and the LAYOUT page (layout/AdsbEditor.tsx) both use it. All
// distances and altitudes are SI (meters); the page converts what it shows.
import { t } from "@lingui/core/macro";
import { distanceM } from "../../core/fields";
import { getSetting, setSetting, subscribeSetting, useSetting } from "../../core/settings";
import { formatQ } from "../../core/units";
import type { AdsbAircraft, AdsbCategory, VehicleState } from "../../core/types";

export const ADSB_KEY = "adsb.display.v1";

/** The aircraft types the page lets the user show or hide (groups of ADS-B emitter categories). */
export type AdsbGroup = "airliner" | "light" | "rotorcraft" | "glider" | "balloon" | "uav" | "ground" | "unknown";

export const ADSB_GROUPS: { id: AdsbGroup; label: string; hint: string; categories: AdsbCategory[] }[] = [
  {
    id: "airliner",
    get label() {
      return t`Airliners and heavy`;
    },
    get hint() {
      return t`Large, high vortex large and heavy aircraft`;
    },
    categories: ["large", "highVortexLarge", "heavy"],
  },
  {
    id: "light",
    get label() {
      return t`Light and small aircraft`;
    },
    get hint() {
      return t`Light, small and highly maneuverable aircraft`;
    },
    categories: ["light", "small", "highlyManeuverable"],
  },
  {
    id: "rotorcraft",
    get label() {
      return t`Helicopters`;
    },
    get hint() {
      return t`Rotorcraft`;
    },
    categories: ["rotorcraft"],
  },
  {
    id: "glider",
    get label() {
      return t`Gliders, ultralights, parachutes`;
    },
    get hint() {
      return t`Gliders, ultralights / hang gliders / paragliders, parachutists`;
    },
    categories: ["glider", "ultraLight", "parachute"],
  },
  {
    id: "balloon",
    get label() {
      return t`Balloons and airships`;
    },
    get hint() {
      return t`Lighter than air`;
    },
    categories: ["lighterThanAir"],
  },
  {
    id: "uav",
    get label() {
      return t`Drones (UAV)`;
    },
    get hint() {
      return t`Unmanned aircraft`;
    },
    categories: ["uav"],
  },
  {
    id: "ground",
    get label() {
      return t`Ground vehicles, obstacles, space`;
    },
    get hint() {
      return t`Emergency and service surface vehicles, fixed obstacles, space vehicles`;
    },
    categories: ["emergencySurface", "serviceSurface", "pointObstacle", "space"],
  },
  {
    id: "unknown",
    get label() {
      return t`Unknown type`;
    },
    get hint() {
      return t`The transponder doesn't say what it is`;
    },
    categories: ["unknown"],
  },
];

const GROUP_OF = new Map<AdsbCategory, AdsbGroup>(ADSB_GROUPS.flatMap((g) => g.categories.map((c) => [c, g.id] as const)));

export function groupOf(c: AdsbCategory): AdsbGroup {
  return GROUP_OF.get(c) ?? "unknown";
}

/** "type": an icon per kind of aircraft (plane, helicopter, glider, balloon, drone). */
export type AdsbIconStyle = "type" | "plane" | "arrow" | "dot";
export const ICON_STYLES: { id: AdsbIconStyle; label: string }[] = [
  {
    id: "type",
    get label() {
      return t`By aircraft type`;
    },
  },
  {
    id: "plane",
    get label() {
      return t({ message: "Airplane", context: "ADS-B icon style" });
    },
  },
  {
    id: "arrow",
    get label() {
      return t({ message: "Arrow", context: "ADS-B icon style" });
    },
  },
  {
    id: "dot",
    get label() {
      return t({ message: "Dot", context: "ADS-B icon style" });
    },
  },
];

export type AdsbLabel = "none" | "callsign" | "callsignAlt";
export const LABELS: { id: AdsbLabel; label: string }[] = [
  {
    id: "none",
    get label() {
      return t({ message: "None", context: "ADS-B label: no label" });
    },
  },
  {
    id: "callsign",
    get label() {
      return t`Callsign`;
    },
  },
  {
    id: "callsignAlt",
    get label() {
      return t`Callsign and altitude`;
    },
  },
];

/** "band": between two altitudes above sea level. "relative": within ± of the selected vehicle's. */
export type AdsbAltFilter = "any" | "band" | "relative";

export interface AdsbSettings {
  /** Display on the Flight Map at all. */
  show: boolean;
  icon: AdsbIconStyle;
  /** Icon size, 1 = the vehicle icon's. */
  size: number;
  color: string;
  /** Aircraft within the alert distance and height, or squawking an emergency code. */
  alertColor: string;
  alertDist: number;
  alertHeight: number;
  label: AdsbLabel;
  /** Only aircraft within this distance of the selected vehicle; null = any distance. */
  maxRange: number | null;
  altFilter: AdsbAltFilter;
  /** Meters above mean sea level ("band"). */
  altMin: number;
  altMax: number;
  /** ± meters from the selected vehicle's altitude ("relative"). */
  altRel: number;
  /** Aircraft types shown; a group missing here is shown. */
  groups: Partial<Record<AdsbGroup, boolean>>;
  /** Hide aircraft not heard for this many seconds (Rust forgets them after 60). */
  hideAfter: number;
}

export const DEFAULT_ADSB: AdsbSettings = {
  show: true,
  icon: "type",
  size: 1,
  color: "#ff8c00",
  alertColor: "#ff2020",
  alertDist: 3704, // 2 nm
  alertHeight: 304.8, // 1000 ft
  label: "callsign",
  maxRange: null,
  altFilter: "any",
  altMin: 0,
  altMax: 6096, // 20 000 ft
  altRel: 609.6, // 2000 ft
  groups: {},
  hideAfter: 30,
};

export const SIZE_RANGE = { min: 0.5, max: 2, step: 0.1 };
export const HIDE_AFTER_CHOICES = [5, 10, 20, 30, 45, 60];

const HEX = /^#[0-9a-f]{6}$/i;

/** Saved choices over the defaults; anything missing or of the wrong kind takes its default. */
export function cleanAdsb(saved: unknown): AdsbSettings {
  const s = (saved && typeof saved === "object" ? saved : {}) as Record<string, unknown>;
  const num = (k: keyof AdsbSettings, min: number, max: number) => {
    const v = s[k];
    return typeof v === "number" && Number.isFinite(v) ? Math.min(max, Math.max(min, v)) : (DEFAULT_ADSB[k] as number);
  };
  const pick = <T extends string>(k: keyof AdsbSettings, ids: readonly T[]) => (ids.includes(s[k] as T) ? s[k] : DEFAULT_ADSB[k]) as T;
  const color = (k: "color" | "alertColor") => (typeof s[k] === "string" && HEX.test(s[k] as string) ? (s[k] as string) : DEFAULT_ADSB[k]);
  const groups: Partial<Record<AdsbGroup, boolean>> = {};
  if (s.groups && typeof s.groups === "object") {
    for (const g of ADSB_GROUPS) {
      const v = (s.groups as Record<string, unknown>)[g.id];
      if (typeof v === "boolean") groups[g.id] = v;
    }
  }
  const range = s.maxRange;
  return {
    show: typeof s.show === "boolean" ? s.show : DEFAULT_ADSB.show,
    icon: pick(
      "icon",
      ICON_STYLES.map((i) => i.id),
    ),
    size: num("size", SIZE_RANGE.min, SIZE_RANGE.max),
    color: color("color"),
    alertColor: color("alertColor"),
    alertDist: num("alertDist", 0, 1e6),
    alertHeight: num("alertHeight", 0, 1e5),
    label: pick(
      "label",
      LABELS.map((l) => l.id),
    ),
    maxRange: typeof range === "number" && Number.isFinite(range) && range > 0 ? range : null,
    altFilter: pick("altFilter", ["any", "band", "relative"] as const),
    altMin: num("altMin", -1000, 1e5),
    altMax: num("altMax", -1000, 1e5),
    altRel: num("altRel", 0, 1e5),
    groups,
    hideAfter: num("hideAfter", 1, 60),
  };
}

let cached: { saved: unknown; value: AdsbSettings } | null = null;

/** The current choices (the same object until they change). */
export function getAdsb(): AdsbSettings {
  const saved = getSetting<unknown>(ADSB_KEY, {});
  if (cached?.saved !== saved) cached = { saved, value: cleanAdsb(saved) };
  return cached!.value;
}

export function setAdsb(patch: Partial<AdsbSettings>) {
  setSetting(ADSB_KEY, { ...getAdsb(), ...patch });
}

export function resetAdsb() {
  setSetting(ADSB_KEY, { ...DEFAULT_ADSB });
}

export const subscribeAdsb = (fn: () => void) => subscribeSetting(ADSB_KEY, fn);

/** The current choices; re-renders when they change. */
export function useAdsb(): AdsbSettings {
  useSetting(ADSB_KEY, {});
  return getAdsb();
}

export const EMERGENCY_SQUAWKS: Record<number, string> = {
  get 7500() {
    return t({ message: "hijack", context: "ADS-B emergency squawk 7500" });
  },
  get 7600() {
    return t({ message: "radio failure", context: "ADS-B emergency squawk 7600" });
  },
  get 7700() {
    return t({ message: "emergency", context: "ADS-B emergency squawk 7700" });
  },
};

/** One aircraft as the map draws it. */
export interface ShownAircraft {
  a: AdsbAircraft;
  /** Meters from the selected vehicle, when it has a position. */
  dist: number | null;
  /** Aircraft altitude minus the vehicle's (m), when both are known. */
  relAlt: number | null;
  /** Close to the vehicle, or squawking an emergency code. */
  alert: boolean;
}

/** The aircraft the user's choices let through, nearest first. Filters that need the vehicle
 *  (range, altitude relative to it) let everything through while it has no position. */
export function filterTraffic(list: AdsbAircraft[], vehicle: VehicleState | null, s: AdsbSettings): ShownAircraft[] {
  const here = vehicle?.hasPosition ? vehicle : null;
  const out: ShownAircraft[] = [];
  for (const a of list) {
    if (a.age > s.hideAfter) continue;
    if (s.groups[groupOf(a.category)] === false) continue;
    const dist = here ? distanceM(here.lat, here.lon, a.lat, a.lon) : null;
    const relAlt = here && a.altitude !== null ? a.altitude - here.altMsl : null;
    if (s.maxRange !== null && dist !== null && dist > s.maxRange) continue;
    if (s.altFilter === "band" && a.altitude !== null && (a.altitude < s.altMin || a.altitude > s.altMax)) continue;
    if (s.altFilter === "relative" && relAlt !== null && Math.abs(relAlt) > s.altRel) continue;
    const near = dist !== null && dist <= s.alertDist && (relAlt === null || Math.abs(relAlt) <= s.alertHeight);
    out.push({ a, dist, relAlt, alert: near || (a.squawk !== null && a.squawk in EMERGENCY_SQUAWKS) });
  }
  return out.sort((x, y) => (x.dist ?? 0) - (y.dist ?? 0));
}

// ------------------------------------------------------------------ text

const categoryLabel = (c: AdsbCategory): string => {
  switch (c) {
    case "unknown":
      return t({ message: "Unknown", context: "ADS-B aircraft type" });
    case "light":
      return t({ message: "Light", context: "ADS-B aircraft type" });
    case "small":
      return t({ message: "Small", context: "ADS-B aircraft type" });
    case "large":
      return t({ message: "Large", context: "ADS-B aircraft type" });
    case "highVortexLarge":
      return t({ message: "High vortex large", context: "ADS-B aircraft type" });
    case "heavy":
      return t({ message: "Heavy", context: "ADS-B aircraft type" });
    case "highlyManeuverable":
      return t({ message: "Highly maneuverable", context: "ADS-B aircraft type" });
    case "rotorcraft":
      return t({ message: "Helicopter", context: "ADS-B aircraft type" });
    case "glider":
      return t({ message: "Glider", context: "ADS-B aircraft type" });
    case "lighterThanAir":
      return t({ message: "Balloon / airship", context: "ADS-B aircraft type" });
    case "parachute":
      return t({ message: "Parachute", context: "ADS-B aircraft type" });
    case "ultraLight":
      return t({ message: "Ultralight", context: "ADS-B aircraft type" });
    case "uav":
      return t({ message: "Drone (UAV)", context: "ADS-B aircraft type" });
    case "space":
      return t({ message: "Space vehicle", context: "ADS-B aircraft type" });
    case "emergencySurface":
      return t({ message: "Emergency vehicle (ground)", context: "ADS-B aircraft type" });
    case "serviceSurface":
      return t({ message: "Service vehicle (ground)", context: "ADS-B aircraft type" });
    case "pointObstacle":
      return t({ message: "Obstacle", context: "ADS-B aircraft type" });
  }
};

export const icaoHex = (icao: number) => icao.toString(16).toUpperCase().padStart(6, "0");
const squawkText = (sq: number) => String(sq).padStart(4, "0") + (EMERGENCY_SQUAWKS[sq] ? ` (${EMERGENCY_SQUAWKS[sq]})` : "");

/** The aircraft's altitude and its kind ("GNSS" / "baro"). */
function altText(a: AdsbAircraft): string {
  if (a.altitude === null) return "—";
  const alt = formatQ("alt", a.altitude, 0);
  return a.altitudeKind === "geometric" ? t`${alt} GNSS` : t({ message: `${alt} baro`, comment: "barometric altitude" });
}

/** The hover box's rows: label → value. */
export function tipRows(s: ShownAircraft): [string, string][] {
  const { a } = s;
  const rows: [string, string][] = [
    ["ICAO", icaoHex(a.icao)],
    [t({ message: "Callsign", context: "ADS-B aircraft" }), a.callsign ?? "—"],
    [t({ message: "Type", context: "ADS-B aircraft type" }), categoryLabel(a.category)],
    [t({ message: "Squawk", context: "ADS-B transponder code" }), a.squawk !== null ? squawkText(a.squawk) : "—"],
    [t({ message: "Alt", context: "ADS-B: altitude, short" }), altText(a)],
    [t({ message: "Speed", context: "ADS-B aircraft" }), a.speed !== null ? formatQ("speed", a.speed, 0) : "—"],
    [t({ message: "VSpeed", context: "ADS-B: vertical speed, short" }), a.vspeed !== null ? formatQ("vspeed", a.vspeed, 1) : "—"],
    [t({ message: "Heading", context: "ADS-B aircraft" }), a.heading !== null ? `${Math.round(a.heading)}°` : "—"],
  ];
  if (s.dist !== null) rows.push([t({ message: "Distance", context: "ADS-B: from the vehicle" }), formatQ("dist", s.dist, 0)]);
  if (s.relAlt !== null)
    rows.push([
      t({ message: "Rel. alt", context: "ADS-B: altitude relative to the vehicle, short" }),
      `${s.relAlt >= 0 ? "+" : "−"}${formatQ("alt", Math.abs(s.relAlt), 0)}`,
    ]);
  if (a.age >= 2) {
    const age = Math.round(a.age);
    rows.push([t`Last heard`, t`${age} s ago`]);
  }
  if (a.simulated) rows.push(["", t({ message: "Simulated", context: "ADS-B: a simulated aircraft" })]);
  return rows;
}

export function labelText(s: ShownAircraft, settings: AdsbSettings): string {
  if (settings.label === "none") return "";
  const name = s.a.callsign ?? icaoHex(s.a.icao);
  if (settings.label === "callsign" || s.a.altitude === null) return name;
  return `${name}\n${formatQ("alt", s.a.altitude, 0)}`;
}

/** For the LAYOUT page: how many aircraft of each type group are in `list`. */
export function countByGroup(list: AdsbAircraft[]): Map<AdsbGroup, number> {
  const counts = new Map<AdsbGroup, number>();
  for (const a of list) {
    const g = groupOf(a.category);
    counts.set(g, (counts.get(g) ?? 0) + 1);
  }
  return counts;
}

// ------------------------------------------------------------------ icons

type Shape = "plane" | "heli" | "glider" | "balloon" | "drone" | "arrow" | "dot";

/** Pointing north in a 32 x 32 box; the map turns them to the aircraft's heading. */
const SHAPES: Record<Shape, string> = {
  plane: `<path d="M16 1.5 L18 11 L30 17.5 L30 20 L18 16.5 L17.5 25 L21.5 28 L21.5 30 L16 28.5 L10.5 30 L10.5 28 L14.5 25 L14 16.5 L2 20 L2 17.5 L14 11 Z"/>`,
  heli: `<path d="M16 6 C19 6 20.5 9 20.5 13 C20.5 17 18.5 19.5 17 20 L17 28 L20 29 L20 30.5 L12 30.5 L12 29 L15 28 L15 20 C13.5 19.5 11.5 17 11.5 13 C11.5 9 13 6 16 6 Z"/><path d="M4 4 L28 22 M28 4 L4 22" stroke-width="2.4" stroke="currentColor"/>`,
  glider: `<path d="M16 3 L17.2 13 L31 15 L31 16.8 L17 16.5 L16.8 26 L20 27.5 L20 29 L16 28.5 L12 29 L12 27.5 L15.2 26 L15 16.5 L1 16.8 L1 15 L14.8 13 Z"/>`,
  balloon: `<path d="M16 2 C22.5 2 26 6.5 26 12 C26 17.5 20 22 17.5 24 L14.5 24 C12 22 6 17.5 6 12 C6 6.5 9.5 2 16 2 Z"/><rect x="13" y="26" width="6" height="4.5" rx="1"/>`,
  drone: `<circle cx="8" cy="8" r="5"/><circle cx="24" cy="8" r="5"/><circle cx="8" cy="24" r="5"/><circle cx="24" cy="24" r="5"/><path d="M16 9 L21 16 L16 23 L11 16 Z"/>`,
  arrow: `<path d="M16 2 L27 29 L16 23 L5 29 Z"/>`,
  dot: `<circle cx="16" cy="16" r="8"/>`,
};

/** Shapes that show a heading (the others aren't turned). */
const POINTED = new Set<Shape>(["plane", "heli", "glider", "drone", "arrow"]);

function shapeFor(style: AdsbIconStyle, c: AdsbCategory): Shape {
  if (style !== "type") return style;
  switch (groupOf(c)) {
    case "rotorcraft":
      return "heli";
    case "glider":
      return "glider";
    case "balloon":
      return "balloon";
    case "uav":
      return "drone";
    case "ground":
      return "dot";
    default:
      return "plane";
  }
}

/** The icon for an aircraft: its SVG (`px` square) and whether to turn it to the heading. */
export function adsbIconSvg(style: AdsbIconStyle, category: AdsbCategory, color: string, px: number): { svg: string; turns: boolean } {
  const shape = shapeFor(style, category);
  return {
    svg: `<svg viewBox="0 0 32 32" width="${px}" height="${px}" style="color:${color}" fill="currentColor" stroke="#000" stroke-width="1.2" stroke-linejoin="round" aria-hidden="true">${SHAPES[shape]}</svg>`,
    turns: POINTED.has(shape),
  };
}

/** Icon size in CSS pixels at size 1 (a little smaller than the vehicle's 40). */
export const ICON_PX = 30;
