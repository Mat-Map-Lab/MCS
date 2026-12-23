import fs from "node:fs";
import path from "node:path";

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const kb = (n) => `${(n / 1000).toFixed(1)} kB`;

/**
 * An HTML page with a collapsible tree of a build: each page (index.html, …), the files it loads at
 * startup and those it loads later (`import()`), and so on down. From the build's manifest.
 *
 * A file many others load is opened up once for each page, where it is nearest to that page; its other places
 * only name it. `largest`: output file -> its largest module, as a file's own name can mislead (React
 * is in one named after another module). `shared`: files marked as loaded by both pages.
 *
 * `languages` (languageFiles): marked with their language, and named beside each page that loads them.
 *
 * Beside the tree, a treemap of what is in the file or page clicked: `modules` is the analyzer's data and
 * `emptyMap` its page (`renderView`) for no files, which gets the data of the ones to show.
 */
export function bundleTree(outDir, { title, modules, emptyMap, largest = new Map(), shared = new Set(), languages }) {
  const noData = "analyzeModule=[]";
  if (emptyMap.split(noData).length !== 2) throw new Error("vite-bundle-analyzer's page changed: bundle-tree.mjs can't put data in it");
  // In a <script>: no "</script>" or "<!--" may show up in it.
  const js = (value) => JSON.stringify(value).replace(/</g, "\\u003c");
  const manifest = JSON.parse(fs.readFileSync(path.join(outDir, ".vite", "manifest.json"), "utf8"));
  const size = (f) => fs.statSync(path.join(outDir, f)).size;
  const total = (files) => [...files].reduce((n, f) => n + size(f), 0);
  const filesOf = (key) => [manifest[key].file, ...(manifest[key].css ?? [])];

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
      return `<span class="name" data-files="${esc(filesOf(key).join(" "))}">${esc(path.basename(file))}</span> <span class="size">${kb(size(file))}${styles}</span> ${tags.filter(Boolean).join(" ")} <small>${esc(what)}</small>`;
    };
    const node = (key, later, parent) => {
      if (home.get(key) !== parent) return `<li class="again">${row(key, later)} <i>opened elsewhere</i></li>`;
      const kids = children(key);
      if (!kids.length) return `<li>${row(key, later)}</li>`;
      return `<li><details><summary>${row(key, later)}</summary><ul>${kids.map(([k, l]) => node(k, l, key)).join("")}</ul></details></li>`;
    };
    return `<section><details open><summary><h2 data-files="${esc([...startup].join(" "))}">${esc(root)}</h2> ${startup.size} files at startup, ${kb(total(startup))}${loadsLanguages ? ` + one language, ${languages.range} (none for English)` : ""}</summary><ul><li>${row(root, false)}</li>${children(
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
  return `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)}</title>
<style>
:root { color-scheme: light dark; --line: light-dark(#c8ccd0, #454b52); --dim: light-dark(#5c636a, #9aa0a6); }
body { display: grid; grid-template-columns: clamp(200px, var(--left, 50%), calc(100% - 200px)) 9px minmax(0, 1fr); height: 100vh; margin: 0; font: 14px/1.6 system-ui, sans-serif; background: light-dark(#fff, #1e2022); color: light-dark(#1b1d20, #e4e6e8); }
h1 { margin: 0; padding-top: 16px; font-size: 20px; }
h2 { display: inline; font-size: 16px; }
.bar { position: sticky; top: 0; padding: 8px 0; background: inherit; }
main .bar { background: light-dark(#fff, #1e2022); }
main { padding: 0 20px 16px; overflow: auto; }
#divider { background: var(--line); border: solid light-dark(#fff, #1e2022); border-width: 0 3px; cursor: col-resize; touch-action: none; }
#divider:hover, #divider:focus-visible, #divider.dragging { background: light-dark(#1769d2, #6fb1ff); border-width: 0 2px; outline: none; }
aside { display: flex; flex-direction: column; min-width: 0; }
aside > div { padding: 8px 12px; }
iframe { flex: 1; width: 100%; border: 0; background: #fff; }
[data-files] { cursor: pointer; }
.picked { outline: 2px solid light-dark(#1769d2, #6fb1ff); outline-offset: 1px; border-radius: 2px; }
input, button { font: inherit; padding: 3px 10px; }
input { width: min(320px, 60vw); }
ul { margin: 0; padding-left: 14px; list-style: none; border-left: 1px solid var(--line); }
li { padding-left: 6px; }
li:not(:has(> details)) { padding-left: 21px; }
summary { cursor: pointer; }
summary:hover, li.again:hover { background: light-dark(#eef1f4, #2a2e33); }
.name { font-weight: 600; }
.size { font-variant-numeric: tabular-nums; }
small, i { color: var(--dim); }
.again .name { font-weight: 400; }
b { padding: 0 6px; border-radius: 3px; font-size: 12px; font-weight: 500; }
.later { background: light-dark(#dbe9ff, #24405f); }
.language { background: light-dark(#d9f2df, #1f4a2b); }
.shared { background: light-dark(#ffe3c2, #5c3d17); }
.hidden { display: none; }
</style>
<main>
<h1>${esc(title)}</h1>
<p>What each page loads, and what those files load. Click a file or a page to see what is in it on the right. Unmarked files load with the file above them; <b class="later">later</b> ones when first needed, and “adds” counts what the page didn't load at startup.${shared.size ? ` <b class="shared">both pages</b>: the recovery page and MCS's own load it.` : ""}</p>
<div class="bar"><input type="search" placeholder="Find a file" aria-label="Find a file"> <button data-open="1">Open all</button> <button data-open="">Close all</button></div>
${body}
${rest}
</main>
<div id="divider" role="separator" aria-orientation="vertical" aria-label="Resize" tabindex="0" title="Drag to resize, double-click for half and half"></div>
<aside>
<div><button data-map="all">Whole bundle</button> <button data-map="languages">Languages</button>${shared.size ? ` <button data-map="shared">Shared by both pages</button>` : ""} <span id="shown"></span></div>
<iframe title="Treemap"></iframe>
</aside>
<script>
const modules = new Map(${js(modules)}.map((m) => [m.filename, m]));
const [before, after] = ${js(emptyMap.split(noData))};
const sharedFiles = ${js(sharedAtStartup)};
const languageFiles = ${js([...languages.files.keys()])};
const map = (label, files, from) => {
  const list = files.map((f) => modules.get(f)).filter((m) => m && m.parsedSize > 0);
  document.querySelector(".picked")?.classList.remove("picked");
  from?.classList.add("picked");
  document.getElementById("shown").textContent = label + (list.length ? "" : ": nothing to show");
  document.querySelector("iframe").srcdoc = list.length ? before + "analyzeModule=" + JSON.stringify(list).replace(/</g, "\\u003c") + after : "";
};
document.querySelector("main").addEventListener("click", (e) => {
  const row = e.target.closest("summary, li");
  const name = row?.querySelector("[data-files]");
  if (name && name.closest("summary, li") === row) map(name.textContent, name.dataset.files.split(" "), name);
});
const maps = { languages: () => map("Languages", languageFiles), all: () => map("Whole bundle", [...modules.keys()]), shared: () => map("Shared by both pages", sharedFiles) };
document.querySelectorAll("[data-map]").forEach((b) => (b.onclick = maps[b.dataset.map]));
maps.all();
// The pointer is captured, or the treemap's frame would take it as soon as it is over it.
const divider = document.getElementById("divider");
const left = (px) => document.body.style.setProperty("--left", (Math.min(Math.max(px, 200), innerWidth - 200) / innerWidth) * 100 + "%");
divider.onpointerdown = (e) => {
  e.preventDefault();
  divider.setPointerCapture(e.pointerId);
  divider.classList.add("dragging");
};
divider.onpointermove = (e) => divider.hasPointerCapture(e.pointerId) && left(e.clientX - 4);
divider.onlostpointercapture = () => divider.classList.remove("dragging");
divider.ondblclick = () => document.body.style.removeProperty("--left");
divider.onkeydown = (e) => {
  const step = { ArrowLeft: -40, ArrowRight: 40 }[e.key];
  if (step) left(divider.offsetLeft + step);
};
const items = [...document.querySelectorAll("li")];
const own = (li) => (li.querySelector(":scope > details > summary") ?? li).textContent.toLowerCase();
const openAll = (open) => document.querySelectorAll("li > details").forEach((d) => (d.open = open));
document.querySelectorAll("[data-open]").forEach((b) => (b.onclick = () => openAll(!!b.dataset.open)));
document.querySelector("input").oninput = (e) => {
  const q = e.target.value.trim().toLowerCase();
  items.forEach((li) => li.classList.toggle("hidden", !!q));
  if (!q) return openAll(false);
  for (const li of items) {
    if (!own(li).includes(q)) continue;
    for (let n = li; n; n = n.parentElement) {
      n.classList.remove("hidden");
      if (n !== li && n.tagName === "DETAILS") n.open = true;
    }
  }
};
</script>
</html>
`;
}
