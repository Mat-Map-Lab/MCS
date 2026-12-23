/** Text for HTML. */
export const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
export const kb = (n) => `${(n / 1000).toFixed(1)} kB`;
/** What a click on an element shows in the treemap (`reportPage`). */
export const shows = (files) => `data-files="${esc(JSON.stringify(files))}"`;

/**
 * An HTML page with a tree (`tree`: <section>s of nested <ul>s) and beside it a treemap of what is
 * clicked in it: an element with `shows([...])`, naming entries of `modules` (their `filename`), or
 * parts of one ([filename, label, label, ...]), or { label, files }: those as one box with a name.
 *
 * `modules` is in vite-bundle-analyzer's form and `emptyMap` its page (`renderView`) for no files, which
 * gets the data of the ones to show. `maps`: a button for each [label, files]; the first shows at the start.
 */
export function reportPage({ title, intro, tree, find, modules, maps, emptyMap }) {
  const noData = "analyzeModule=[]";
  if (emptyMap.split(noData).length !== 2) throw new Error("vite-bundle-analyzer's page changed: report-page.mjs can't put data in it");
  // In a <script>: no "</script>" or "<!--" may show up in it.
  const js = (value) => JSON.stringify(value).replace(/</g, "\\u003c");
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
section section { margin-left: 4px; padding-left: 14px; border-left: 1px solid var(--line); }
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
${intro}
<div class="bar"><input type="search" placeholder="${esc(find)}" aria-label="${esc(find)}"> <button data-open="1">Open all</button> <button data-open="">Close all</button></div>
${tree}
</main>
<div id="divider" role="separator" aria-orientation="vertical" aria-label="Resize" tabindex="0" title="Drag to resize, double-click for half and half"></div>
<aside>
<div>${maps.map(([label]) => `<button data-map="${esc(label)}">${esc(label)}</button>`).join(" ")} <span id="shown"></span></div>
<iframe title="Treemap"></iframe>
</aside>
<script>
const modules = new Map(${js(modules)}.map((m) => [m.filename, m]));
const [before, after] = ${js(emptyMap.split(noData))};
const maps = new Map(${js(maps)});
// A path: the names of parts within parts of a module.
const part = (path) => {
  let at = modules.get(path[0]);
  for (const label of path.slice(1)) at = (at.source.length ? at.source : at.groups).find((g) => g.label === label);
  return { ...at, label: path.join("/"), filename: path.join("/"), source: at.source.length ? at.source : at.groups };
};
const pick = (files) => files.map((f) => (Array.isArray(f) ? part(f) : f.files ? box(f) : modules.get(f))).filter((m) => m && m.parsedSize > 0);
const box = ({ label, files }) => {
  const source = pick(files).map((m) => ({ ...m, label: m.filename, groups: m.source.length ? m.source : m.groups }));
  const sum = (size) => source.reduce((n, m) => n + m[size], 0);
  return { label, filename: label, parsedSize: sum("parsedSize"), mapSize: 0, gzipSize: sum("gzipSize"), brotliSize: sum("brotliSize"), source, groups: [], stats: [], imports: [] };
};
const map = (label, files, from) => {
  const list = pick(files);
  document.querySelector(".picked")?.classList.remove("picked");
  from?.classList.add("picked");
  document.getElementById("shown").textContent = label + (list.length ? "" : ": nothing to show");
  document.querySelector("iframe").srcdoc = list.length ? before + "analyzeModule=" + JSON.stringify(list).replace(/</g, "\\u003c") + after : "";
};
document.querySelector("main").addEventListener("click", (e) => {
  const row = e.target.closest("summary, li");
  const name = row?.querySelector("[data-files]");
  if (name && name.closest("summary, li") === row) map(name.textContent, JSON.parse(name.dataset.files), name);
});
document.querySelectorAll("[data-map]").forEach((b) => (b.onclick = () => map(b.dataset.map, maps.get(b.dataset.map))));
document.querySelector("[data-map]").click();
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
    if (li.className.includes("again") || !own(li).includes(q)) continue;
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
