// Fuzzy search, shared by REVIEW's fields (logReview/fieldSearch.ts) and the setup screens'
// Find (shell/SetupScreen.tsx). Each word typed matches when its letters appear in order in a
// thing's name, its full id, its unit or its description; letters together, at the start of a word
// or a capital score more, gaps less. A word with a typo ("airsped") or one that means the same
// ("altitude" for Alt) matches too. Every word must match.

/** Words that mean the same in log names and docs: ArduPilot's abbreviations and the words for
 *  them. Ours, so the search finds like things without the downloaded documentation too. */
const SYNONYMS: string[][] = [
  ["airspeed", "as", "aspd", "arsp", "tas", "eas"],
  ["alt", "altitude", "height", "agl", "amsl"],
  ["climb", "crt", "climbrate", "vz", "vertical", "sink"],
  ["spd", "speed", "velocity", "vel", "gspd", "groundspeed"],
  ["hdg", "heading", "yaw", "course", "gcrs"],
  ["roll", "bank"],
  ["pitch", "nose"],
  ["batt", "battery", "bat"],
  ["volt", "voltage", "volts", "vcc"],
  ["curr", "current", "amps"],
  ["mah", "consumed", "curtot", "capacity"],
  ["energy", "wh", "enrgtot"],
  ["thr", "throttle", "thrust", "thrin", "throut", "tho"],
  ["temp", "temperature"],
  ["rc", "radio", "rcin", "stick"],
  ["rssi", "signal", "link"],
  ["servo", "pwm", "rcou", "output"],
  ["lat", "latitude"],
  ["lng", "lon", "longitude"],
  ["vibe", "vibration", "vib", "clip"],
  ["accel", "acceleration", "acc"],
  ["gyro", "rotation", "rate"],
  ["mag", "compass", "magnetometer"],
  ["baro", "barometer", "pressure", "press"],
  ["gps", "gnss"],
  ["sats", "satellites", "nsats", "numsats"],
  ["hdop", "vdop", "dop", "precision"],
  ["ekf", "nkf", "xkf", "estimate", "estimator", "innovation"],
  ["rpm", "esc", "motor"],
  ["elev", "elevator"],
  ["ail", "aileron"],
  ["rudd", "rudder"],
  ["flap", "flaps"],
  ["des", "desired", "target", "demanded"],
  ["err", "error"],
  ["wind", "vwn", "vwe", "wn", "we"],
  ["dist", "distance", "range", "rngfnd", "rfnd", "lidar"],
  ["terr", "terrain"],
  ["att", "attitude", "ahrs"],
  ["wp", "waypoint", "wpdist", "nav", "navigation"],
  ["mem", "memory", "freemem"],
  ["cpu", "load", "perf"],
  ["pos", "position"],
];
const SYNONYM_OF = new Map<string, string[]>();
for (const group of SYNONYMS) for (const w of group) SYNONYM_OF.set(w, [...(SYNONYM_OF.get(w) ?? []), ...group.filter((x) => x !== w)]);

// Fuzzy scoring (the fuzzy finders' way): each letter matched scores, more at a word's start or
// a capital and when it follows the last one; a gap costs its start and its length.
const MATCH = 16;
const BOUNDARY = 8;
const FIRST_CHAR = 10;
const CAMEL = 7;
const CONSECUTIVE = 4;
const GAP_START = 2;

const isAlnum = (c: string) => /[a-z0-9]/i.test(c);
function bonusAt(s: string, j: number): number {
  if (j === 0) return FIRST_CHAR;
  const p = s[j - 1];
  const c = s[j];
  if (!isAlnum(p)) return BOUNDARY;
  if (p >= "a" && p <= "z" && c >= "A" && c <= "Z") return CAMEL;
  if (/[0-9]/.test(p) !== /[0-9]/.test(c)) return CAMEL - 1;
  return 0;
}

/** How well `p` (lower case) matches `s` fuzzily, 0..1 (0: its letters aren't all there in order). */
export function fuzzy(p: string, s: string): number {
  const n = p.length;
  const m = s.length;
  if (!n || n > m) return 0;
  const lower = s.toLowerCase();
  // prev[j]: the best score with p[i - 1] matched at s[j] (-Infinity: can't be).
  let prev = new Array<number>(m).fill(-Infinity);
  for (let i = 0; i < n; i++) {
    const cur = new Array<number>(m).fill(-Infinity);
    // Best of prev[k] + k over k <= j - 2 (a gap before j: costs GAP_START + its length).
    let run = -Infinity;
    for (let j = i; j < m; j++) {
      if (j >= 2 && i > 0) run = Math.max(run, prev[j - 2] + (j - 2));
      if (lower[j] !== p[i]) continue;
      const here = MATCH + bonusAt(s, j);
      if (i === 0) {
        cur[j] = here;
        continue;
      }
      const together = j > 0 ? prev[j - 1] + CONSECUTIVE : -Infinity;
      const apart = run - j - GAP_START + 1;
      const best = Math.max(together, apart);
      if (best > -Infinity) cur[j] = best + here;
    }
    prev = cur;
  }
  const raw = Math.max(...prev);
  if (raw === -Infinity) return 0;
  // Out of the best a word this long could score (all together, starting a word).
  const most = n * MATCH + FIRST_CHAR + (n - 1) * (BOUNDARY + CONSECUTIVE);
  return Math.max(0.01, Math.min(1, raw / most));
}

/** Edits (insert, delete, change, swap two) from a to b, or more than `max`. */
function edits(a: string, b: string, max: number): number {
  if (Math.abs(a.length - b.length) > max) return max + 1;
  const d: number[][] = Array.from({ length: a.length + 1 }, (_, i) => [i, ...Array<number>(b.length).fill(0)]);
  for (let j = 1; j <= b.length; j++) d[0][j] = j;
  for (let i = 1; i <= a.length; i++) {
    let best = Infinity;
    for (let j = 1; j <= b.length; j++) {
      const c = a[i - 1] === b[j - 1] ? 0 : 1;
      d[i][j] = Math.min(d[i - 1][j] + 1, d[i][j - 1] + 1, d[i - 1][j - 1] + c);
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) d[i][j] = Math.min(d[i][j], d[i - 2][j - 2] + 1);
      best = Math.min(best, d[i][j]);
    }
    if (best > max) return max + 1;
  }
  return d[a.length][b.length];
}
const typos = (n: number) => (n >= 8 ? 2 : n >= 4 ? 1 : 0);
export const words = (s: string) =>
  s
    .toLowerCase()
    .split(/[^a-z0-9]+/)
    .filter(Boolean);

/** One thing's texts to match, each with how much a match there counts. */
export interface Haystack {
  name: string;
  /** Its name with what it belongs to ("GPS[0].Alt", "Calibrate.Compass"). */
  id: string;
  unit: string;
  /** What it is, in words. */
  doc: string;
  /** What the thing it belongs to is (a log message's description). */
  msgDoc: string;
  docWords: string[];
}

// How much each place counts, and the least a fuzzy match there must score (documentation is
// long: a scattered match there is noise).
const IN_NAME = 100;
const IN_ID = 90;
const IN_UNIT = 40;
const IN_DOC = 60;
const IN_MSG_DOC = 30;
const DOC_MIN = 0.5;
const TYPO = 35;
const SYNONYM = 0.8;
/** Matches kept: those scoring at least this share of the best one. Far below it is noise (a
 *  short word's letters are in order in many names). */
export const KEEP = 0.35;

/** A like word against a thing: only as a whole name or word, or a name's start (a short
 *  abbreviation matched fuzzily would match nearly everything). */
function synonymScore(w: string, h: Haystack): { score: number; byDoc: boolean } {
  const name = h.name.toLowerCase();
  if (name === w) return { score: IN_NAME, byDoc: false };
  if (words(h.id).includes(w)) return { score: IN_ID, byDoc: false };
  if (w.length >= 3 && name.startsWith(w)) return { score: 0.8 * IN_NAME, byDoc: false };
  if (w.length >= 3 && h.docWords.includes(w)) return { score: IN_DOC, byDoc: true };
  return { score: 0, byDoc: false };
}

/** One word against a thing: its best match, and whether that was in the documentation. */
function termScore(t: string, h: Haystack): { score: number; byDoc: boolean } {
  const one = (w: string) => {
    const byName = Math.max(IN_NAME * fuzzy(w, h.name), IN_ID * fuzzy(w, h.id), h.unit ? IN_UNIT * fuzzy(w, h.unit) : 0);
    const docMatch = (text: string) => {
      if (w.length < 3 || !text) return 0;
      const f = fuzzy(w, text);
      return f >= DOC_MIN ? f : 0;
    };
    let byDoc = Math.max(IN_DOC * docMatch(h.doc), IN_MSG_DOC * docMatch(h.msgDoc));
    const k = typos(w.length);
    if (k && !byName && !byDoc && h.docWords.some((x) => x.length >= 4 && edits(w, x, k) <= k)) byDoc = TYPO;
    const typoName = k && !byName && edits(w, h.name.toLowerCase(), k) <= k ? TYPO : 0;
    const name = Math.max(byName, typoName);
    return name >= byDoc ? { score: name, byDoc: false } : { score: byDoc, byDoc: true };
  };
  let best = one(t);
  for (const s of SYNONYM_OF.get(t) ?? []) {
    const r = synonymScore(s, h);
    if (r.score * SYNONYM > best.score) best = { score: r.score * SYNONYM, byDoc: r.byDoc };
  }
  return best;
}

/** A query's words. */
export const queryTerms = (query: string) => query.toLowerCase().split(/\s+/).filter(Boolean);

/** Every word against one thing: the sum of their matches, 0 when any of them doesn't match. */
export function matchAll(terms: string[], h: Haystack): { score: number; byDoc: boolean } {
  let score = 0;
  let byDoc = false;
  for (const t of terms) {
    const r = termScore(t, h);
    if (!r.score) return { score: 0, byDoc: false };
    score += r.score;
    byDoc ||= r.byDoc;
  }
  return { score, byDoc };
}

/** The items that match `query`, the best first (all of them, in order, for none). */
export function searchItems<T>(items: T[], query: string, textOf: (item: T) => { name: string; id: string; doc: string }): T[] {
  const terms = queryTerms(query);
  if (!terms.length) return items;
  const scored = items.map((item) => {
    const x = textOf(item);
    return { item, score: matchAll(terms, { ...x, unit: "", msgDoc: "", docWords: words(x.doc) }).score };
  });
  const cut = KEEP * Math.max(0, ...scored.map((x) => x.score));
  return scored
    .filter((x) => x.score > 0 && x.score >= cut)
    .sort((a, b) => b.score - a.score)
    .map((x) => x.item);
}
