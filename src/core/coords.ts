// How positions are shown: decimal degrees, degrees-minutes-seconds, UTM or MGRS (SYSTEM > Settings, setting
// `coords.format.v1`). Like the other units, this changes only what is shown: positions inside
// MCS (telemetry, plans, files, what is sent to the vehicle) stay latitude / longitude in degrees.
//
// UTM / MGRS on WGS 84, with Krüger's series to sixth order in n (C. F. F. Karney, "Transverse
// Mercator with an accuracy of a few nanometers", J. Geodesy 85 (2011)), sub-millimeter inside a
// zone. UTM covers 80°S to 84°N; nearer the poles (UPS) positions are shown in degrees.
import { t } from "@lingui/core/macro";
import { getSetting, setSetting, subscribeSetting, useSetting } from "./settings";

export type CoordFormat = "dd" | "dms" | "utm" | "mgrs";

export const COORD_FORMATS: { id: CoordFormat; name: string }[] = [
  {
    id: "dd",
    get name() {
      return t`Decimal degrees (latitude, longitude)`;
    },
  },
  {
    id: "dms",
    get name() {
      return t`Degrees, minutes, seconds (latitude, longitude)`;
    },
  },
  {
    id: "utm",
    get name() {
      return t`UTM (zone and band, easting, northing)`;
    },
  },
  {
    id: "mgrs",
    get name() {
      return t`MGRS (grid zone, 100 km square, 1 m)`;
    },
  },
];

export const COORD_KEY = "coords.format.v1";

const isFormat = (v: unknown): v is CoordFormat => COORD_FORMATS.some((f) => f.id === v);

export function getCoordFormat(): CoordFormat {
  const v = getSetting<string>(COORD_KEY, "dd");
  return isFormat(v) ? v : "dd";
}

export const setCoordFormat = (f: CoordFormat) => setSetting(COORD_KEY, f);

/** The chosen format; re-renders when it changes. */
export function useCoordFormat(): CoordFormat {
  useSetting(COORD_KEY, "dd");
  return getCoordFormat();
}

/** For non-React code (map overlays): call `fn` when the format changes. */
export const subscribeCoordFormat = (fn: () => void) => subscribeSetting(COORD_KEY, fn);

// ------------------------------------------------------------------ UTM

const A_AXIS = 6378137;
const F = 1 / 298.257223563;
const K0 = 0.9996;
const E = Math.sqrt(F * (2 - F));
const N = F / (2 - F);
const N2 = N * N,
  N3 = N2 * N,
  N4 = N3 * N,
  N5 = N4 * N,
  N6 = N5 * N;
/** Rectifying radius. */
const AR = (A_AXIS / (1 + N)) * (1 + N2 / 4 + N4 / 64 + N6 / 256);
const ALPHA = [
  N / 2 - (2 * N2) / 3 + (5 * N3) / 16 + (41 * N4) / 180 - (127 * N5) / 288 + (7891 * N6) / 37800,
  (13 * N2) / 48 - (3 * N3) / 5 + (557 * N4) / 1440 + (281 * N5) / 630 - (1983433 * N6) / 1935360,
  (61 * N3) / 240 - (103 * N4) / 140 + (15061 * N5) / 26880 + (167603 * N6) / 181440,
  (49561 * N4) / 161280 - (179 * N5) / 168 + (6601661 * N6) / 7257600,
  (34729 * N5) / 80640 - (3418889 * N6) / 1995840,
  (212378941 * N6) / 319334400,
];
const BETA = [
  N / 2 - (2 * N2) / 3 + (37 * N3) / 96 - N4 / 360 - (81 * N5) / 512 + (96199 * N6) / 604800,
  N2 / 48 + N3 / 15 - (437 * N4) / 1440 + (46 * N5) / 105 - (1118711 * N6) / 3870720,
  (17 * N3) / 480 - (37 * N4) / 840 - (209 * N5) / 4480 + (5569 * N6) / 90720,
  (4397 * N4) / 161280 - (11 * N5) / 504 - (830251 * N6) / 7257600,
  (4583 * N5) / 161280 - (108847 * N6) / 3991680,
  (20648693 * N6) / 638668800,
];
const RAD = Math.PI / 180;
const BANDS = "CDEFGHJKLMNPQRSTUVWX";

export interface Utm {
  zone: number;
  /** Latitude band letter, C (80°S) to X (72-84°N); N and above are the northern hemisphere. */
  band: string;
  easting: number;
  /** With the 10 000 km false northing south of the equator. */
  northing: number;
}

/** UTM zone, with the Norway and Svalbard exceptions. */
function zoneOf(lat: number, lon: number): number {
  let zone = Math.floor((lon + 180) / 6) + 1;
  if (zone > 60) zone = 60; // lon = 180
  if (lat >= 56 && lat < 64 && lon >= 3 && lon < 12) zone = 32;
  if (lat >= 72) {
    if (lon >= 0 && lon < 9) zone = 31;
    else if (lon >= 9 && lon < 21) zone = 33;
    else if (lon >= 21 && lon < 33) zone = 35;
    else if (lon >= 33 && lon < 42) zone = 37;
  }
  return zone;
}

const bandOf = (lat: number) => BANDS[Math.min(19, Math.max(0, Math.floor((lat + 80) / 8)))];

/** Inside UTM's range (80°S to 84°N); null nearer the poles or for a bad position. */
export function toUtm(lat: number, lon: number): Utm | null {
  if (!Number.isFinite(lat) || !Number.isFinite(lon) || lat < -80 || lat >= 84) return null;
  lon = ((((lon + 180) % 360) + 360) % 360) - 180;
  const zone = zoneOf(lat, lon);
  const lam = (lon - (zone * 6 - 183)) * RAD;
  const tau = Math.tan(lat * RAD);
  const sigma = Math.sinh(E * Math.atanh((E * tau) / Math.sqrt(1 + tau * tau)));
  const tauP = tau * Math.sqrt(1 + sigma * sigma) - sigma * Math.sqrt(1 + tau * tau);
  const xiP = Math.atan2(tauP, Math.cos(lam));
  const etaP = Math.asinh(Math.sin(lam) / Math.sqrt(tauP * tauP + Math.cos(lam) ** 2));
  let xi = xiP,
    eta = etaP;
  for (let j = 1; j <= 6; j++) {
    xi += ALPHA[j - 1] * Math.sin(2 * j * xiP) * Math.cosh(2 * j * etaP);
    eta += ALPHA[j - 1] * Math.cos(2 * j * xiP) * Math.sinh(2 * j * etaP);
  }
  return {
    zone,
    band: bandOf(lat),
    easting: K0 * AR * eta + 500000,
    northing: K0 * AR * xi + (lat < 0 ? 10000000 : 0),
  };
}

/** Back to degrees; `north` = the northern hemisphere (band N or above). */
export function fromUtm(zone: number, north: boolean, easting: number, northing: number): { lat: number; lon: number } {
  const x = easting - 500000;
  const y = north ? northing : northing - 10000000;
  const xi = y / (K0 * AR),
    eta = x / (K0 * AR);
  let xiP = xi,
    etaP = eta;
  for (let j = 1; j <= 6; j++) {
    xiP -= BETA[j - 1] * Math.sin(2 * j * xi) * Math.cosh(2 * j * eta);
    etaP -= BETA[j - 1] * Math.cos(2 * j * xi) * Math.sinh(2 * j * eta);
  }
  const tauP = Math.sin(xiP) / Math.sqrt(Math.sinh(etaP) ** 2 + Math.cos(xiP) ** 2);
  const lam = Math.atan2(Math.sinh(etaP), Math.cos(xiP));
  let tau = tauP;
  for (let i = 0; i < 10; i++) {
    const s = Math.sinh(E * Math.atanh((E * tau) / Math.sqrt(1 + tau * tau)));
    const ti = tau * Math.sqrt(1 + s * s) - s * Math.sqrt(1 + tau * tau);
    const d = ((tauP - ti) / Math.sqrt(1 + ti * ti)) * ((1 + (1 - E * E) * tau * tau) / ((1 - E * E) * Math.sqrt(1 + tau * tau)));
    tau += d;
    if (Math.abs(d) < 1e-12) break;
  }
  return { lat: Math.atan(tau) / RAD, lon: lam / RAD + (zone * 6 - 183) };
}

// ------------------------------------------------------------------ MGRS

const COL_SETS = ["ABCDEFGH", "JKLMNPQR", "STUVWXYZ"];
const ROWS = "ABCDEFGHJKLMNPQRSTUV";

/** "16T DM 47953 34134" (1 m; digits are truncated, as MGRS does). Null outside UTM's range. */
export function toMgrs(lat: number, lon: number): string | null {
  const u = toUtm(lat, lon);
  if (!u) return null;
  const col = COL_SETS[(u.zone - 1) % 3][Math.floor(u.easting / 100000) - 1];
  const row = ROWS[(Math.floor(u.northing / 100000) + (u.zone % 2 === 0 ? 5 : 0)) % 20];
  const digits = (v: number) => String(Math.floor(v % 100000)).padStart(5, "0");
  return `${u.zone}${u.band} ${col}${row} ${digits(u.easting)} ${digits(u.northing)}`;
}

/** Degrees from an MGRS reference ("16TDM4795334134", spaces allowed, 1-5 digit pairs; the
 *  southwest corner of the square it names). Null when it isn't one. */
export function parseMgrs(text: string): { lat: number; lon: number } | null {
  const m = /^(\d{1,2})([C-HJ-NP-X])([A-HJ-NP-Z])([A-HJ-NP-V])(\d*)$/i.exec(text.replace(/\s+/g, ""));
  if (!m || m[5].length % 2 || m[5].length > 10) return null;
  const zone = Number(m[1]);
  const band = m[2].toUpperCase();
  if (zone < 1 || zone > 60) return null;
  const col = COL_SETS[(zone - 1) % 3].indexOf(m[3].toUpperCase());
  const rowIdx = ROWS.indexOf(m[4].toUpperCase());
  if (col < 0 || rowIdx < 0) return null;
  const half = m[5].length / 2;
  const scale = 10 ** (5 - half);
  const e = (col + 1) * 100000 + (half ? Number(m[5].slice(0, half)) * scale : 0);
  let n = ((((rowIdx - (zone % 2 === 0 ? 5 : 0)) % 20) + 20) % 20) * 100000 + (half ? Number(m[5].slice(half)) * scale : 0);
  // The row letters repeat every 2000 km: take the first northing at or above the band's south edge.
  const bandLat = -80 + BANDS.indexOf(band) * 8;
  const north = band >= "N";
  const minN = toUtm(bandLat, zone * 6 - 183)!.northing;
  while (n < minN - 100000) n += 2000000;
  return fromUtm(zone, north, e, n);
}

/** Degrees from UTM text: "16T 449494 4634344" (zone and latitude band, easting, northing in
 *  meters; an "E" / "N" or "m" after a number is allowed). Null when it isn't one. */
export function parseUtm(text: string): { lat: number; lon: number } | null {
  const m = /^(\d{1,2})\s*([C-HJ-NP-X])[\s,]+(\d+(?:\.\d+)?)\s*(?:m\s*)?E?[\s,]+(\d+(?:\.\d+)?)\s*(?:m\s*)?N?$/i.exec(text.trim());
  if (!m) return null;
  const zone = Number(m[1]),
    e = Number(m[3]),
    n = Number(m[4]);
  if (zone < 1 || zone > 60 || e < 100000 || e > 900000 || n > 10000000) return null;
  return fromUtm(zone, m[2].toUpperCase() >= "N", e, n);
}

/** Degrees from degrees / minutes / seconds text: `41°51'33.8"N 87°36'30.6"W`, `N41 51 33.8,
 *  W87 36 30.6`, `41 51.564 N 87 36.51 W` (degrees and minutes), or signed without letters
 *  (`41 51 33.8, -87 36 30.6`, latitude first). With N / S / E / W letters either order works.
 *  Only the last number of each half may have a fraction. Null when it isn't one. */
export function parseDms(text: string): { lat: number; lon: number } | null {
  const clean = text.toUpperCase().replace(/[°º˚′″'",;]/g, " ");
  const tokens = clean.match(/[NSEW]|[-+]?\d+(?:\.\d+)?/g) ?? [];
  if (clean.replace(/[NSEW]|[-+]?\d+(?:\.\d+)?/g, "").trim() !== "") return null;
  const isLetter = (t: string) => /^[NSEW]$/.test(t);
  const letters = tokens.filter(isLetter).length;
  let groups: { hemi?: string; nums: string[] }[];
  if (letters === 2) {
    groups = [];
    const prefix = isLetter(tokens[0]!);
    if (!prefix && !isLetter(tokens[tokens.length - 1]!)) return null;
    let cur: string[] = [];
    let hemi: string | undefined;
    for (const t of tokens) {
      if (!isLetter(t)) cur.push(t);
      else if (prefix) {
        if (hemi !== undefined) groups.push({ hemi, nums: cur });
        hemi = t;
        cur = [];
      } else {
        groups.push({ hemi: t, nums: cur });
        cur = [];
      }
    }
    if (prefix) groups.push({ hemi, nums: cur });
  } else if (letters === 0) {
    if (tokens.length % 2) return null;
    const half = tokens.length / 2;
    groups = [{ nums: tokens.slice(0, half) }, { nums: tokens.slice(half) }];
  } else return null;
  if (groups.length !== 2) return null;
  const value = ({ hemi, nums }: { hemi?: string; nums: string[] }): number | null => {
    if (nums.length < 1 || nums.length > 3) return null;
    // Only the degrees may carry a sign (and not with a letter); only the last number a fraction.
    if (nums.slice(1).some((n) => /[-+]/.test(n)) || (hemi && /[-+]/.test(nums[0]))) return null;
    if (nums.slice(0, -1).some((n) => n.includes("."))) return null;
    const [d, m = 0, s = 0] = nums.map(Number);
    if (m >= 60 || s >= 60) return null;
    const v = Math.abs(d) + m / 60 + s / 3600;
    const neg = nums[0].startsWith("-") || hemi === "S" || hemi === "W";
    return neg ? -v : v;
  };
  const a = value(groups[0]),
    b = value(groups[1]);
  if (a === null || b === null) return null;
  const latFirst = (h?: string) => h === undefined || h === "N" || h === "S";
  const [h0, h1] = [groups[0].hemi, groups[1].hemi];
  if (h0 !== undefined && latFirst(h0) === latFirst(h1)) return null; // N and S, or E and W
  return latFirst(h0) ? { lat: a, lon: b } : { lat: b, lon: a };
}

/** A typed position: "lat, lon" in degrees, degrees-minutes-seconds, UTM or MGRS; only `format`
 *  when one is given. Null when it is none of them. */
export function parsePosition(text: string, format?: CoordFormat): { lat: number; lon: number } | null {
  const degrees = () => {
    const d = /^\s*([-+]?\d+(?:\.\d+)?)\s*[,\s]\s*([-+]?\d+(?:\.\d+)?)\s*$/.exec(text);
    return d ? { lat: Number(d[1]), lon: Number(d[2]) } : null;
  };
  const p =
    format === "dd"
      ? degrees()
      : format === "dms"
        ? parseDms(text)
        : format === "utm"
          ? parseUtm(text)
          : format === "mgrs"
            ? parseMgrs(text)
            : (degrees() ?? parseUtm(text) ?? parseMgrs(text) ?? parseDms(text));
  return p && Math.abs(p.lat) <= 90 && Math.abs(p.lon) <= 180 ? p : null;
}

// ------------------------------------------------------------------ display

const dd = (lat: number, lon: number, decimals: number) => `${lat.toFixed(decimals)}, ${lon.toFixed(decimals)}`;

/** One angle as 41°51'33.840"N; `secDecimals` places on the seconds (rounding carries into the
 *  minutes and degrees, never 60"). */
function dmsPart(v: number, pos: string, neg: string, secDecimals: number): string {
  const scale = 10 ** secDecimals;
  const total = Math.round(Math.abs(v) * 3600 * scale); // in 1/scale seconds
  const d = Math.floor(total / (3600 * scale));
  const m = Math.floor((total % (3600 * scale)) / (60 * scale));
  const s = (total % (60 * scale)) / scale;
  const sec = s.toFixed(secDecimals).padStart(secDecimals ? 3 + secDecimals : 2, "0");
  return `${d}°${String(m).padStart(2, "0")}'${sec}"${v < 0 && total > 0 ? neg : pos}`;
}

/** Degrees / minutes / seconds. `decimals` is the decimal-degree precision asked for: the seconds
 *  get 4 fewer places (7 → 0.001", about 3 cm), 0 to 3. */
export function toDms(lat: number, lon: number, decimals = 7): string {
  const sd = Math.min(3, Math.max(0, decimals - 4));
  return `${dmsPart(lat, "N", "S", sd)} ${dmsPart(lon, "E", "W", sd)}`;
}

/** A position as the user chose to see it. `decimals` is for decimal degrees (also used where UTM
 *  doesn't reach, past 84°N / 80°S) and sets the seconds' places; UTM and MGRS are to the meter. */
export function formatPosition(lat: number, lon: number, decimals = 7, format: CoordFormat = getCoordFormat()): string {
  if (format === "dms") {
    if (Number.isFinite(lat) && Number.isFinite(lon)) return toDms(lat, lon, decimals);
  } else if (format === "utm") {
    const u = toUtm(lat, lon);
    if (u) return `${u.zone}${u.band} ${Math.floor(u.easting)} ${Math.floor(u.northing)}`;
  } else if (format === "mgrs") {
    const m = toMgrs(lat, lon);
    if (m) return m;
  }
  return dd(lat, lon, decimals);
}

/** The position in every format, one per line (for a tooltip). */
export function positionTitle(lat: number, lon: number, decimals = 7): string {
  return COORD_FORMATS.map((f) => `${f.id.toUpperCase()}: ${formatPosition(lat, lon, decimals, f.id)}`).join("\n");
}
