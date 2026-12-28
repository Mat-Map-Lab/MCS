// Writes crates/ui/mcs-render/stars/stars.bin, the stars behind the globe, from the HYG star database
// (its license and what is changed: SOURCE.txt beside it). Only needed to change what is in it.
//
//   node scripts/stars.mjs [hyg_v44.csv.gz]   (downloaded when not given)
//
// Small rather than simple, compressed with Brotli. First 32 colors of 3 bytes (sRGB). Then the stars, sorted
// by u, each of these for all of them before the next, a byte each:
//   how much further u is than the last one's; v, its low byte; v, its high byte;
//   (magnitude + 1.5) * 20; which color
// u and v: the direction in J2000 axes, laid flat as an octahedron, 0-65535. Read by stars.rs.
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { brotliCompressSync, constants, gunzipSync } from "node:zlib";

const COMMIT = "53e3df311869e813ace5f1ad2ec4ce909f13256c";
const SHA256 = "00b349893b9a53106dd488d8371e8d2fa586043e500bb3cdb8bff3931682197d";
const URL = `https://codeberg.org/astronexus/hyg/media/commit/${COMMIT}/data/hyg/CURRENT/hyg_v44.csv.gz`;
const OUT = path.join(import.meta.dirname, "..", "crates", "ui", "mcs-render", "stars", "stars.bin");
const FAINTEST = 6;
/** Years since J2000 the stars are moved on by their own motion. */
const YEARS = 27;
/** The colors: from this color index (B-V) on, this far apart. */
const [BLUEST, STEP] = [-0.3, 0.08];

const file = process.argv[2] ? fs.readFileSync(process.argv[2]) : Buffer.from(await (await fetch(URL)).arrayBuffer());
if (createHash("sha256").update(file).digest("hex") !== SHA256) throw new Error("not the expected file");

const cells = (line) => [...line.matchAll(/("[^"]*"|[^,]*)(?:,|$)/g)].map((m) => m[1].replaceAll('"', ""));
const [head, ...lines] = gunzipSync(file).toString("utf8").trim().split(/\r?\n/);
const names = cells(head);
const column = (name) => {
  const i = names.indexOf(name);
  if (i < 0) throw new Error(`no column ${name}`);
  return i;
};
const [ID, RA, DEC, PM_RA, PM_DEC, MAG, CI] = ["id", "ra", "dec", "pmra", "pmdec", "mag", "ci"].map(column);

/** A color index (B-V) as sRGB, its largest part 255: the star as a black body. */
function color(bv) {
  // Its temperature: Ballesteros 2012, "New insights into black bodies", eq. 14.
  const t = Math.min(25000, Math.max(1667, 4600 * (1 / (0.92 * bv + 1.7) + 1 / (0.92 * bv + 0.62))));
  // The Planckian locus in CIE xy: Kim et al.'s cubic splines.
  const poly = (v, [a, b, c, d]) => ((a * v + b) * v + c) * v + d;
  const x = poly(1000 / t, t < 4000 ? [-0.2661239, -0.234358, 0.8776956, 0.17991] : [-3.0258469, 2.1070379, 0.2226347, 0.24039]);
  const y = poly(x, t < 2222 ? [-1.1063814, -1.3481102, 2.18555832, -0.20219683] : t < 4000 ? [-0.9549476, -1.37418593, 2.09137015, -0.16748867] : [3.081758, -5.8733867, 3.75112997, -0.37001483]);
  const [X, Z] = [x / y, (1 - x - y) / y];
  const rgb = [3.2406 * X - 1.5372 - 0.4986 * Z, -0.9689 * X + 1.8758 + 0.0415 * Z, 0.0557 * X - 0.204 + 1.057 * Z].map((v) => Math.max(0, v));
  const most = Math.max(...rgb);
  return rgb.map((v) => v / most).map((v) => Math.round(255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055)));
}

const MAS = Math.PI / 180 / 3600e3;
const stars = lines
  .map(cells)
  // The first is the Sun.
  .filter((c) => c[ID] !== "0" && c[MAG] !== "" && Number(c[MAG]) <= FAINTEST)
  .map((c) => {
    const [ra, dec] = [(Number(c[RA]) * Math.PI) / 12, (Number(c[DEC]) * Math.PI) / 180];
    const [sa, ca, sd, cd] = [Math.sin(ra), Math.cos(ra), Math.sin(dec), Math.cos(dec)];
    const [e, n] = [Number(c[PM_RA]) * MAS * YEARS, Number(c[PM_DEC]) * MAS * YEARS];
    const at = [cd * ca - sa * e - sd * ca * n, cd * sa + ca * e - sd * sa * n, sd + cd * n];
    // A few faint ones have no color index: white.
    const bv = c[CI] === "" ? 0.3 : Number(c[CI]);
    const [x, y, z] = at.map((v) => v / at.reduce((sum, v) => sum + Math.abs(v), 0));
    const fold = (a, b) => (z < 0 ? (1 - Math.abs(b)) * (a < 0 ? -1 : 1) : a);
    const [u, v] = [fold(x, y), fold(y, x)].map((a) => Math.round(((a + 1) / 2) * 65535));
    return { u, v, mag: Math.round((Number(c[MAG]) + 1.5) * 20), color: Math.min(31, Math.max(0, Math.round((bv - BLUEST) / STEP))) };
  })
  .sort((a, b) => a.u - b.u);

const steps = stars.map((s, i) => s.u - (stars[i - 1]?.u ?? 0));
const columns = [steps, stars.map((s) => s.v & 255), stars.map((s) => s.v >> 8), stars.map((s) => s.mag), stars.map((s) => s.color)];
if (columns.flat().some((v) => !(v >= 0 && v <= 255))) throw new Error("doesn't fit in a byte");
const palette = Array.from({ length: 32 }, (_, i) => color(BLUEST + i * STEP)).flat();
const out = brotliCompressSync(Buffer.from([...palette, ...columns.flat()]), { params: { [constants.BROTLI_PARAM_QUALITY]: constants.BROTLI_MAX_QUALITY } });
fs.writeFileSync(OUT, out);
console.log(`${stars.length} stars, ${out.length} bytes`);
