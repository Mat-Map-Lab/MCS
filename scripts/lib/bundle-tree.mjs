import fs from "node:fs";
import path from "node:path";
import { esc, kb, shows } from "./report-page.mjs";

/**
 * For reportPage (`intro`, `tree`, `maps`), a collapsible tree of a build: each page (index.html, …), the files it loads at
 * startup and those it loads later (`import()`), and so on down. From the build's manifest.
 *
 * A file many others load is opened up once for each page, where it is nearest to that page; its other places
 * only name it. `largest`: output file -> its largest module, as a file's own name can mislead (React
 * is in one named after another module). `shared`: files marked as loaded by both pages.
 *
 * `languages` (languageFiles): marked with their language, and named beside each page that loads them.
 *
 * `modules`: the analyzer's data. `embedded` (embeddedUi): file -> its bytes in the exe, shown too if given.
 */
export function bundleTree(outDir, { modules, largest, shared, languages, embedded }) {
  const manifest = JSON.parse(fs.readFileSync(path.join(outDir, ".vite", "manifest.json"), "utf8"));
  const size = (f) => fs.statSync(path.join(outDir, f)).size;
  const total = (files) => [...files].reduce((n, f) => n + size(f), 0);
  const filesOf = (key) => [manifest[key].file, ...(manifest[key].css ?? [])];

  const inExe = (files) => (embedded ? ` (${kb(files.reduce((n, f) => n + (embedded.get(f) ?? 0), 0))} in the exe)` : "");

  /** The files `key` needs before it runs: its own and those of all it imports. */
  const needs = (key, seen = new Set(), files = new Set()) => {
    if (seen.has(key)) return files;
    seen.add(key);
    for (const f of filesOf(key)) files.add(f);
    for (const k of manifest[key].imports ?? []) needs(k, seen, files);
    return files;
  };
  const children = (key) => {
    const now = [...new Set(manifest[key].imports ?? [])];
    const later = [...new Set(manifest[key].dynamicImports ?? [])].filter((k) => !now.includes(k));
    const bySize = (a, b) => total(filesOf(b)) - total(filesOf(a));
    return [...now.sort(bySize).map((k) => [k, false]), ...later.sort(bySize).map((k) => [k, true])];
  };

  // Without the language files, as in check:bundle's total: they have their own map.
  const sharedAtStartup = shared.size ? [...needs("recovery.html")].filter((f) => shared.has(f)) : [];
  const reached = new Set();
  const page = (root) => {
    const startup = needs(root);
    // Breadth first: where each file is opened up (its first, nearest place).
    const home = new Map([[root, null]]);
    for (const queue = [root]; queue.length;) {
      const key = queue.shift();
      for (const f of filesOf(key)) reached.add(f);
      for (const [k] of children(key)) {
        if (home.has(k)) continue;
        home.set(k, key);
        queue.push(k);
      }
    }
    const loadsLanguages = [...home.keys()].some((k) => languages.files.has(manifest[k].file));
    const row = (key, later) => {
      const [file, ...css] = filesOf(key);
      const adds = later ? total([...needs(key)].filter((f) => !startup.has(f))) : 0;
      const tags = [
        later && `<b class="later">${startup.has(file) ? "later, already loaded" : `later, adds ${kb(adds)}`}</b>`,
        languages.files.has(file) && `<b class="language">language: ${esc(languages.files.get(file))}</b>`,
        shared.has(file) && `<b class="shared">both pages</b>`,
      ];
      const big = largest.get(file);
      const what = [manifest[key].src ?? "", big && `largest: ${big}`].filter(Boolean).join(" · ");
      const styles = css.map((f) => ` + ${esc(path.basename(f))} ${kb(size(f))}`).join("");
      return `<span class="name" ${shows(filesOf(key))}>${esc(path.basename(file))}</span> <span class="size">${kb(size(file))}${styles}${inExe(filesOf(key))}</span> ${tags.filter(Boolean).join(" ")} <small>${esc(what)}</small>`;
    };
    const node = (key, later, parent) => {
      if (home.get(key) !== parent) return `<li class="again">${row(key, later)} <i>opened elsewhere</i></li>`;
      const kids = children(key);
      if (!kids.length) return `<li>${row(key, later)}</li>`;
      return `<li><details><summary>${row(key, later)}</summary><ul>${kids.map(([k, l]) => node(k, l, key)).join("")}</ul></details></li>`;
    };
    return `<section><details open><summary><h2 ${shows([...startup])}>${esc(root)}</h2> ${startup.size} files at startup, ${kb(total(startup))}${inExe([...startup])}${loadsLanguages ? ` + one language, ${languages.range} (none for English)` : ""}</summary><ul><li>${row(root, false)}</li>${children(
      root,
    )
      .map(([k, l]) => node(k, l, root))
      .join("")}</ul></details></section>`;
  };

  const pages = Object.keys(manifest).filter((k) => manifest[k].isEntry);
  const body = pages.map(page).join("\n");
  const others = fs
    .readdirSync(outDir, { recursive: true })
    .map((f) => f.replaceAll("\\", "/"))
    .filter((f) => /\.(m?js|css)$/.test(f) && !reached.has(f));
  const rest = others.length
    ? `<section><details><summary><h2>Not in the tree</h2> loaded another way (by address, as workers are)</summary><ul>${others.map((f) => `<li><span class="name">${esc(path.basename(f))}</span> <span class="size">${kb(size(f))}</span></li>`).join("")}</ul></details></section>`
    : "";
  return {
    intro: `<p>What each page loads, and what those files load. Click a file or a page to see what is in it on the right. Unmarked files load with the file above them; <b class="later">later</b> ones when first needed, and “adds” counts what the page didn't load at startup.${shared.size ? ` <b class="shared">both pages</b>: the recovery page and MCS's own load it.` : ""}</p>`,
    tree: `${body}\n${rest}`,
    maps: [
      ["Whole bundle", modules.map((m) => m.filename)],
      ["Languages", [...languages.files.keys()]],
      ...(shared.size ? [["Shared by both pages", sharedAtStartup]] : []),
    ],
  };
}
