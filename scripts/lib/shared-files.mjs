import fs from "node:fs";
import path from "node:path";

/**
 * What the recovery page loads that MCS's own page loads too, at startup or later, from a build's
 * manifest (`build.manifest`); null in a build without the recovery page. Vite puts a module both
 * pages use in a file of its own, never in two, so whole files are compared.
 *
 * `later`: shared files the recovery page loads only when needed (the language files: one, unless the
 * UI is in English). Not in `files` or the totals.
 */
export function sharedFiles(outDir) {
  const manifest = JSON.parse(fs.readFileSync(path.join(outDir, ".vite", "manifest.json"), "utf8"));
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
  const sum = (list, ext) => list.filter((f) => f.endsWith(ext)).reduce((n, f) => n + fs.statSync(path.join(outDir, f)).size, 0);
  const part = (what, ext) => {
    const [n, all] = [sum(files, ext), sum(page, ext)];
    return `${what} ${(n / 1000).toFixed(1)} of ${(all / 1000).toFixed(1)} kB (${all ? ((n / all) * 100).toFixed(0) : 0} %)`;
  };
  return { files, later, text: `recovery page, shared with MCS's page: ${part("JS", ".js")}, ${part("CSS", ".css")}` };
}
