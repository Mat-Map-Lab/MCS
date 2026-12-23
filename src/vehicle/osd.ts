// VEHICLE > OSD, the logic: ArduPilot's on-screen display (the overlay on the FPV video). Which
// screens and items the vehicle has comes from its parameters (OSDn_<ITEM>_EN / _X / _Y), so an
// item MCS doesn't know works too; what an item looks like in the preview is only a rough sample.
// Screens, positions and grids: https://ardupilot.org/plane/docs/common-osd-overview.html;
// resolutions: OSDn_TXT_RES in https://ardupilot.org/plane/docs/parameters.html.
import { t } from "@lingui/core/macro";

export type Get = (name: string) => number | undefined;

/** The layout screens. OSD5 / OSD6 are ArduPilot's parameter menus (other parameters). */
export const SCREENS = [1, 2, 3, 4] as const;
export type Screen = (typeof SCREENS)[number];

/** OSD_TYPE / OSD_TYPE2: MSP, where the goggles or the air unit draw the items themselves. */
const MSP = 3;
/** OSD_TYPE / OSD_TYPE2: MSP DisplayPort, the only one with HD text resolutions. */
const MSP_DISPLAYPORT = 5;

export interface Grid {
  cols: number;
  rows: number;
}
const SD: Grid = { cols: 30, rows: 16 };
/** OSDn_TXT_RES, by value. */
const RESOLUTIONS: Grid[] = [SD, { cols: 50, rows: 18 }, { cols: 60, rows: 22 }, { cols: 53, rows: 20 }];
/** Rows an analog NTSC picture shows of the 16 (PAL shows all). */
export const NTSC_ROWS = 13;

/** The characters a screen has: OSDn_TXT_RES, which counts only with an MSP DisplayPort OSD. */
export function gridOf(screen: Screen, get: Get): Grid {
  const displayPort = get("OSD_TYPE") === MSP_DISPLAYPORT || get("OSD_TYPE2") === MSP_DISPLAYPORT;
  return (displayPort && RESOLUTIONS[get(`OSD${screen}_TXT_RES`) ?? 0]) || SD;
}

export interface OsdItem {
  /** ArduPilot's name of it: "ALTITUDE". */
  id: string;
  on: boolean;
  x: number;
  y: number;
}

export const itemParam = (screen: Screen, id: string, field: "EN" | "X" | "Y") => `OSD${screen}_${id}_${field}`;

/** The items of one screen the vehicle has, in its list's order (none while the screen is off:
 *  ArduPilot lists them only once OSDn_ENABLE is 1). */
export function osdItems(screen: Screen, names: Iterable<string>, get: Get): OsdItem[] {
  const pattern = new RegExp(`^OSD${screen}_(.+)_EN$`);
  const items: OsdItem[] = [];
  for (const name of names) {
    const id = pattern.exec(name)?.[1];
    if (!id) continue;
    const x = get(itemParam(screen, id, "X"));
    const y = get(itemParam(screen, id, "Y"));
    if (x !== undefined && y !== undefined) items.push({ id, on: !!get(name), x, y });
  }
  return items;
}

export const clampTo = (n: number, size: number) => Math.min(size - 1, Math.max(0, Math.round(n)));

/** The item's position is outside the screen's characters: it isn't drawn. */
export const offGrid = (i: { x: number; y: number }, g: Grid) => i.x < 0 || i.y < 0 || i.x >= g.cols || i.y >= g.rows;

/** Roughly what an item draws: its lines, and where its position is in them (most items start
 *  at their position; the horizon and the compass are centered on it). */
export interface Sample {
  lines: string[];
  dx: number;
  dy: number;
}

const blankRows = (n: number) => Array.from({ length: n }, () => "");
/** One line starting at the item's position. */
const SAMPLES: Record<string, string> = {
  ALTITUDE: " 120m",
  BAT_VOLT: "▮16.2V",
  RSSI: "▂99",
  CURRENT: "12.5A",
  BATUSED: " 850mAh",
  SATS: "SAT14",
  FLTMODE: "FBWA",
  MESSAGE: "MESSAGES FROM THE AUTOPILOT",
  GSPEED: "G↑ 65k",
  HOME: "⌂↑ 350m",
  HEADING: "270°",
  THROTTLE: " 45%",
  WIND: "W↑ 12k",
  ASPEED: "A  68k",
  VSPEED: "↑2.5",
  ESCTEMP: " 45°",
  ESCRPM: "8.2kr",
  ESCAMPS: "12.0A",
  GPSLAT: "φ  41.8594300",
  GPSLONG: "λ -87.6086870",
  ROLL: "R 12°",
  PITCH: "P  3°",
  TEMP: " 25°",
  HDOP: "HD0.80",
  WAYPOINT: "WP 3↑ 420m",
  XTRACK: "X  2m",
  DIST: "D 12.4km",
  FLTIME: "T  8:42",
  CLIMBEFF: "↑E1.2m",
  EFF: "E 95mAh",
  BTEMP: " 26°",
  ATEMP: " 24°",
  BAT2_VLT: "▮16.1V",
  BAT2USED: " 420mAh",
  ASPD1: "A  68k",
  ASPD2: "A  67k",
  CLK: "◷14:30",
  CRSSHAIR: "-+-",
  HOMEDIST: "350m",
  HOMEDIR: "↑",
  POWER: "200W",
  CELLVOLT: "4.05V",
  BATTBAR: "[■■■■□□]",
  ARMING: "DISARMED",
  PLUSCODE: "86HJV99R+QG",
  CALLSIGN: "CALLSIGN",
  CURRENT2: " 3.2A",
  VTX_PWR: " 600mW",
  TER_HGT: "  95mT",
  AVGCELLV: "▮4.05V",
  RESTVOLT: "▮16.4V",
  FENCE: "F",
  RNGF: "R 12.4m",
  ACRVOLT: "▮4.10V",
  RPM: "1800rpm",
  LINK_Q: "LQ99",
  RC_PWR: "100mW",
  RSSIDBM: "▂ -60dBm",
  RC_SNR: "SNR 10dB",
  RC_ANT: "ANT1",
  RC_LQ: "LQ99",
};

/** Rows of the sidebars without OSD_SB_V_EXT, and the columns between them without OSD_SB_H_OFS. */
const SIDEBAR_ROWS = 7;
const SIDEBAR_GAP = 16;

export function sampleOf(id: string, get: Get): Sample {
  if (id === "HORIZON") return { lines: [...blankRows(4), "────+────", ...blankRows(4)], dx: -4, dy: -4 };
  if (id === "COMPASS") return { lines: ["W · N · E"], dx: -4, dy: 0 };
  if (id === "STATS") return { lines: ["  MAX", "G  92k", " 24.1A", "  180m", "⌂ 1.2km", "D 14.0km"], dx: 0, dy: 0 };
  if (id === "SIDEBARS") {
    const rows = SIDEBAR_ROWS + 2 * Math.max(0, get("OSD_SB_V_EXT") ?? 0);
    const at = SIDEBAR_GAP + Math.max(0, get("OSD_SB_H_OFS") ?? 0);
    const lines = Array.from({ length: rows }, (_, i) => (i === rows >> 1 ? " 68k▸".padEnd(at) + "◂120m" : "    ┤".padEnd(at) + "├"));
    return { lines, dx: 0, dy: 0 };
  }
  return { lines: [SAMPLES[id] ?? id], dx: 0, dy: 0 };
}

export const sampleSize = (s: Sample) => ({ w: Math.max(1, ...s.lines.map((l) => l.length)), h: s.lines.length });

/** Items documented "(MSP OSD only)" (OSDn_POWER_EN… in
 *  https://ardupilot.org/plane/docs/parameters.html): the other OSD types never draw them, though
 *  most are on by default, all at the same position as RSSI. */
const MSP_ONLY = new Set(["CRSSHAIR", "HOMEDIST", "HOMEDIR", "POWER", "CELLVOLT", "BATTBAR", "ARMING"]);

/** The vehicle's OSD type can draw this item. */
export const drawable = (id: string, get: Get) => !MSP_ONLY.has(id) || get("OSD_TYPE") === MSP || get("OSD_TYPE2") === MSP;

/** Items meant to have others drawn over them. */
const BACKDROPS = new Set(["HORIZON", "SIDEBARS", "CRSSHAIR"]);

/** The shown items that use a character another one uses too, with the ids of those. As exact as
 *  the samples are: an item's real width varies with its value. */
export function overlaps(items: OsdItem[], get: Get): Map<string, string[]> {
  const cells = new Map<string, string[]>();
  for (const i of items) {
    if (!i.on || BACKDROPS.has(i.id) || !drawable(i.id, get)) continue;
    const s = sampleOf(i.id, get);
    s.lines.forEach((line, r) =>
      [...line].forEach((c, k) => {
        if (c === " ") return;
        const at = `${i.x + s.dx + k}/${i.y + s.dy + r}`;
        cells.set(at, [...(cells.get(at) ?? []), i.id]);
      }),
    );
  }
  const found = new Map<string, Set<string>>();
  for (const ids of cells.values()) for (const a of ids) for (const b of ids) if (a !== b) found.set(a, (found.get(a) ?? new Set()).add(b));
  return new Map([...found].map(([id, others]) => [id, [...others]]));
}

export interface OsdWrite {
  name: string;
  value: number;
}

/** The writes that make the item look like `to`: only what differs. */
function itemWrites(screen: Screen, now: OsdItem, to: Omit<OsdItem, "id">): OsdWrite[] {
  const out: OsdWrite[] = [];
  // Positions first: an item turned on appears where it belongs.
  if (now.x !== to.x) out.push({ name: itemParam(screen, now.id, "X"), value: to.x });
  if (now.y !== to.y) out.push({ name: itemParam(screen, now.id, "Y"), value: to.y });
  if (now.on !== to.on) out.push({ name: itemParam(screen, now.id, "EN"), value: to.on ? 1 : 0 });
  return out;
}

/** The writes that make `to` look like `from`: each item both screens have, only what differs. */
export function copyWrites(from: Screen, to: Screen, names: string[], get: Get): OsdWrite[] {
  const target = new Map(osdItems(to, names, get).map((i) => [i.id, i]));
  return osdItems(from, names, get).flatMap((i) => {
    const old = target.get(i.id);
    return old ? itemWrites(to, old, i) : [];
  });
}

/** The writes that put a screen's items (shown or not, position) back to their defaults, as the
 *  vehicle reported them (`defaultOf`); one whose default isn't known stays as it is. */
export function resetWrites(screen: Screen, names: string[], get: Get, defaultOf: Get): OsdWrite[] {
  return osdItems(screen, names, get).flatMap((i) => {
    const on = defaultOf(itemParam(screen, i.id, "EN"));
    return itemWrites(screen, i, {
      on: on === undefined ? i.on : !!on,
      x: defaultOf(itemParam(screen, i.id, "X")) ?? i.x,
      y: defaultOf(itemParam(screen, i.id, "Y")) ?? i.y,
    });
  });
}

export interface OsdField {
  name: string;
  label: string;
  bits?: boolean;
}

/** The settings every screen shares, by section. A function: `t` runs when shown. */
export const sharedFields = (): { title: string; fields: OsdField[] }[] => [
  {
    title: t({ message: "Display", context: "OSD settings section" }),
    fields: [
      { name: "OSD_UNITS", label: t`Units` },
      { name: "OSD_FONT", label: t({ message: "Font", context: "OSD font number" }) },
      { name: "OSD_H_OFFSET", label: t`Horizontal offset` },
      { name: "OSD_V_OFFSET", label: t`Vertical offset` },
      { name: "OSD_MSG_TIME", label: t`Message time` },
      { name: "OSD_CELL_COUNT", label: t`Battery cells` },
      { name: "OSD_SB_H_OFS", label: t`Sidebar spacing` },
      { name: "OSD_SB_V_EXT", label: t`Sidebar height` },
      { name: "OSD_OPTIONS", label: t({ message: "Options", context: "OSD option bits" }), bits: true },
    ],
  },
  {
    title: t`Switching screens`,
    fields: [
      { name: "OSD_CHAN", label: t`Switch channel` },
      { name: "OSD_SW_METHOD", label: t`Switch method` },
      { name: "OSD_ARM_SCR", label: t`Screen on arming` },
      { name: "OSD_DSARM_SCR", label: t`Screen on disarming` },
      { name: "OSD_FS_SCR", label: t`Screen on failsafe` },
    ],
  },
  {
    title: t`Warning levels (the item blinks)`,
    fields: [
      { name: "OSD_W_BATVOLT", label: t`Battery voltage` },
      { name: "OSD_W_RESTVOLT", label: t`Resting voltage` },
      { name: "OSD_W_AVGCELLV", label: t`Cell voltage` },
      { name: "OSD_W_ACRVOLT", label: t`Resting cell voltage` },
      { name: "OSD_W_RSSI", label: "RSSI" },
      { name: "OSD_W_LQ", label: t`Link quality` },
      { name: "OSD_W_SNR", label: t`Link SNR` },
      { name: "OSD_W_NSAT", label: t`Satellites` },
      { name: "OSD_W_TERR", label: t`Height above terrain` },
    ],
  },
];
