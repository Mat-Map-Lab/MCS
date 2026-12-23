import fs from "node:fs";
import path from "node:path";

const readManifest = (outDir) => JSON.parse(fs.readFileSync(path.join(outDir, ".vite", "manifest.json"), "utf8"));
const kb = (n) => `${(n / 1000).toFixed(1)} kB`;
const percent = (n, of) => `${of ? ((n / of) * 100).toFixed(1) : 0} %`;
const allFiles = (outDir) => fs.readdirSync(outDir, { recursive: true }).map((f) => f.replaceAll("\\", "/"));
/** The bytes of the files in `list` whose name matches `ext`. */
const sum = (outDir, list, ext) => list.filter((f) => ext.test(f)).reduce((n, f) => n + fs.statSync(path.join(outDir, f)).size, 0);
const JS = /\.m?js$/;

/**
 * The language files of a build (src/locales/<id>/index.ts; `files`: file -> language) and a line about
 * them. A page loads one, or none in English, which is in the code: so they are in no page's total.
 */
export function languageFiles(outDir) {
  const files = new Map();
  for (const chunk of Object.values(readManifest(outDir))) {
    const id = /^src\/locales\/([^/]+)\/index\.ts$/.exec(chunk.src ?? "")?.[1];
    if (id) files.set(chunk.file, id);
  }
  if (!files.size) throw new Error("no language files in the build: did src/locales/ move? (shared-files.mjs)");
  const sizes = [...files.keys()].map((f) => sum(outDir, [f], JS)).sort((a, b) => a - b);
  const total = sizes.reduce((a, b) => a + b, 0);
  const range = `${kb(sizes[0])} to ${kb(sizes.at(-1))}`;
  const all = percent(total, sum(outDir, allFiles(outDir), JS));
  return {
    files,
    range,
    line: `languages: ${files.size} besides English, one loaded at a time, ${range} each; ${kb(total)} in all, ${all} of the whole bundle's JS`,
  };
}

/**
 * What the recovery page loads that MCS's own page loads too, at startup or later, from a build's
 * manifest (`build.manifest`); null in a build without the recovery page. Vite puts a module both
 * pages use in a file of its own, never in two, so whole files are compared.
 *
 * `later`: shared files the recovery page loads only when needed (the language files, `languageFiles`).
 * Not in `files` or the totals.
 */
export function sharedFiles(outDir) {
  const manifest = readManifest(outDir);
  if (!manifest["recovery.html"]) return null;
  const load = (entry, lazy) => {
    const seen = new Set();
    const files = new Set();
    const visit = (key) => {
      if (seen.has(key)) return;
      seen.add(key);
      const chunk = manifest[key];
      for (const f of [chunk.file, ...(chunk.css ?? [])]) files.add(f);
      for (const k of [...(chunk.imports ?? []), ...(lazy ? (chunk.dynamicImports ?? []) : [])]) visit(k);
    };
    visit(entry);
    return files;
  };
  const mcs = load("index.html", true);
  const page = [...load("recovery.html", false)];
  const files = page.filter((f) => mcs.has(f));
  const later = [...load("recovery.html", true)].filter((f) => mcs.has(f) && !page.includes(f));
  const all = allFiles(outDir);
  const part = (what, ext) => {
    const [own, whole, both] = [page, all, files].map((list) => sum(outDir, list, ext));
    return `${what} ${kb(own)}, ${percent(own, whole)} of the whole bundle's ${kb(whole)}; ${kb(both)} of it (${percent(both, own)}) shared with MCS's page`;
  };
  return { files, later, lines: [`recovery page: ${part("JS", JS)}`, `recovery page: ${part("CSS", /\.css$/)}`] };
}
