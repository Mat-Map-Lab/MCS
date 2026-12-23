// `npm run analyze:exe`: everything in mcs.exe on one page. Builds MCS as a release is, with a map from the
// linker, and opens a tree of the Rust code (crates, modules, functions), the UI's files (which file loads
// which, as `npm run analyze`) and the rest by size and, beside it, a treemap of the one clicked. All in
// bytes of the exe: the UI is compressed in it.
//
//   npm run analyze:exe                    build, then report (minutes: the whole release build)
//   npm run analyze:exe -- --no-build      report on the last build made for it
//   npm run analyze:exe -- --no-open       only write the report
//
// It builds in target/analyze/, so target/release/ (the exe other checks measure) stays as it is; dist/ gets
// the UI, as in any release build. Windows only: it reads the map of Microsoft's linker.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";
import { renderView } from "vite-bundle-analyzer";
import { bundleTree } from "./lib/bundle-tree.mjs";
import { dataParts, embeddedUi } from "./lib/exe-parts.mjs";
import { readFunctions } from "./lib/linker-map.mjs";
import { openReport } from "./lib/open-report.mjs";
import { esc, kb, reportPage, shows } from "./lib/report-page.mjs";
import { buildUi, uiFacts } from "./lib/ui-build.mjs";

const { values } = parseArgs({ options: { "no-build": { type: "boolean" }, "no-open": { type: "boolean" } } });
if (process.platform !== "win32") {
  console.error("analyze:exe works on Windows only: it reads the map of Microsoft's linker");
  process.exit(1);
}
const ROOT = path.resolve(import.meta.dirname, "..");
const target = path.join(ROOT, "target", "analyze");
const mapFile = path.join(target, "mcs.map");
const exe = path.join(target, "release", "mcs.exe");
// The UI as built for the exe, with its manifest, and the analyzer's data about it.
const ui = path.join(target, "ui");
const uiModulesFile = path.join(target, "ui-modules.json");

if (!values["no-build"]) {
  // Built first, as `tauri build` does, and put where Tauri takes it from.
  fs.mkdirSync(target, { recursive: true });
  fs.writeFileSync(uiModulesFile, JSON.stringify(await buildUi({ root: ROOT, mode: "production", outDir: ui })));
  const dist = path.join(ROOT, "dist");
  fs.rmSync(dist, { recursive: true, force: true });
  fs.cpSync(ui, dist, { recursive: true, filter: (f) => path.basename(f) !== ".vite" });
  const cargo = ["rustc", "--locked", "--release", "-p", "mcs", "--bin", "mcs", "--features", "tauri/custom-protocol", "--target-dir", target];
  execFileSync("cargo", [...cargo, "--", `-Clink-arg=/MAP:${mapFile}`], { cwd: ROOT, stdio: "inherit" });
}
if (![mapFile, exe, uiModulesFile].every((f) => fs.existsSync(f))) {
  console.error("no build to report on: run `npm run analyze:exe` without --no-build");
  process.exit(1);
}

const map = fs.readFileSync(mapFile, "latin1");
const { functions, codeBytes } = readFunctions(map);
const exeBytes = fs.statSync(exe).size;
const meta = JSON.parse(execFileSync("cargo", ["metadata", "--no-deps", "--format-version", "1", "--locked"], { cwd: ROOT, maxBuffer: 1e8 }));
const ours = new Set(meta.packages.flatMap((p) => p.targets.map((t) => t.name.replaceAll("-", "_"))));

// Crates, modules, functions: { bytes, count, kids }. Copies of a generic function for different types
// have the same path, so they add up in one place.
const add = (node, bytes, piece) => ((node.bytes += bytes), (node.count += piece ? 0 : 1), node);
const empty = () => ({ bytes: 0, count: 0, kids: new Map() });
const all = empty();
for (const { crate, parts, bytes, piece } of functions) {
  let node = add(all, bytes, piece);
  for (const part of [crate, ...parts]) {
    if (!node.kids.has(part)) node.kids.set(part, empty());
    node = add(node.kids.get(part), bytes, piece);
  }
}
const bySize = (node) => [...node.kids].sort((a, b) => b[1].bytes - a[1].bytes);

/** Parts smaller than this are counted together: thousands of tiny boxes and rows help nobody. */
const SMALL = 1000;
const SMALL_TREE = 5000;
/** A treemap entry. A function with others inside it (closures) has its own bytes as a part. */
const entry = (label, node) => {
  const kids = bySize(node);
  const inside = kids.reduce((n, [, k]) => n + k.bytes, 0);
  const big = kids.filter(([, k]) => k.bytes >= SMALL);
  const small = kids.filter(([, k]) => k.bytes < SMALL);
  const groups = big.map(([l, k]) => entry(l, k));
  const rest = small.reduce((n, [, k]) => n + k.bytes, 0);
  if (groups.length && rest) groups.push(leaf(`(${small.length} smaller)`, rest));
  if (groups.length && node.bytes > inside) groups.push(leaf("(itself)", node.bytes - inside));
  return { ...leaf(label, node.bytes), groups };
};
const leaf = (label, bytes) => ({
  label,
  filename: label,
  parsedSize: bytes,
  mapSize: 0,
  gzipSize: bytes,
  brotliSize: bytes,
  groups: [],
  source: [],
  stats: [],
  imports: [],
});

const crates = bySize(all);
const crateModules = crates.map(([name, node]) => {
  const e = entry(name, node);
  return { ...e, source: e.groups.length ? e.groups : [leaf(name, node.bytes)], groups: [] };
});
const percent = (n) => `${((n / exeBytes) * 100).toFixed(1)} %`;
const copies = (n) => (n > 1 ? `${n} functions` : "");
const row = (trail, node) => {
  const mine = trail.length === 1 && ours.has(trail[0]) ? ` <b class="shared">MCS</b>` : "";
  return `<span class="name" ${shows([trail])}>${esc(trail.at(-1))}</span> <span class="size">${kb(node.bytes)}, ${percent(node.bytes)}</span>${mine} <small>${copies(node.count)}</small>`;
};
const item = (trail, node) => {
  const kids = bySize(node).filter(([, k]) => k.bytes >= SMALL_TREE);
  if (!kids.length) return `<li>${row(trail, node)}</li>`;
  return `<li><details><summary>${row(trail, node)}</summary><ul>${kids.map(([l, k]) => item([...trail, l], k)).join("")}</ul></details></li>`;
};
const names = crates.map(([name]) => name);
const ownNames = names.filter((n) => ours.has(n));
const total = (list) => list.reduce((n, name) => n + all.kids.get(name).bytes, 0);

// The UI, each file at its size in the exe, and the modules in it at their share of that.
const embedded = embeddedUi(target, ui);
const uiModules = JSON.parse(fs.readFileSync(uiModulesFile, "utf8"));
const scaled = (m, by) => ({
  ...m,
  ...Object.fromEntries(["parsedSize", "gzipSize", "brotliSize"].map((k) => [k, m.parsedSize * by])),
  source: (m.source ?? []).map((g) => scaled(g, by)),
  groups: (m.groups ?? []).map((g) => scaled(g, by)),
});
const known = new Map(uiModules.map((m) => [m.filename, m]));
const uiInExe = [...embedded].map(([file, bytes]) => {
  const m = known.get(file);
  return m?.parsedSize ? scaled(m, bytes / m.parsedSize) : leaf(file, bytes);
});
const uiFiles = [...embedded.keys()];
const uiBytes = [...embedded.values()].reduce((a, b) => a + b, 0);
const uiBefore = uiFiles.reduce((n, f) => n + fs.statSync(path.join(ui, f)).size, 0);
const { both, languages, largest } = uiFacts(ui, uiModules);
const bundle = bundleTree(ui, { modules: uiModules, largest, shared: both, languages, embedded });

const data = dataParts({ map, exeBytes, codeBytes, uiBytes });
const dataNames = [...data.keys()];
const dataBytes = [...data.values()].reduce((a, b) => a + b, 0);

const others = names.filter((n) => !ours.has(n));
const heading = (title, files, bytes, what, body) =>
  `<section><details open><summary><h2 ${shows(files)}>${title}</h2> ${kb(bytes)}, ${percent(bytes)} <small>${what}</small></summary>${body}</details></section>`;
const crateList = (list) => `<ul>${list.map((n) => item([n], all.kids.get(n))).join("")}</ul>`;
const dataList = `<ul>${dataNames.map((n) => `<li><span class="name" ${shows([n])}>${esc(n)}</span> <span class="size">${kb(data.get(n))}, ${percent(data.get(n))}</span></li>`).join("")}</ul>`;

const title = "What is in mcs.exe";
const html = reportPage({
  title,
  intro: `<p>mcs.exe is ${kb(exeBytes)}. Click anything to see what is in it on the right, in bytes of the exe. “std for this crate”: generic code of Rust's library made for that crate's types. Rust parts under ${SMALL_TREE / 1000} kB are only in the map, those under ${SMALL / 1000} kB only as a sum. The UI is compressed in the exe: a file's own size is as the page loads it, and what is inside a file is shown at its share. ${bundle.intro.slice(bundle.intro.indexOf("Unmarked files"))}`,
  tree: [
    heading("MCS's Rust code", ownNames, total(ownNames), `${ownNames.length} crates`, crateList(ownNames)),
    heading("Other Rust and C code", others, total(others), `${others.length} crates`, crateList(others)),
    heading("UI", uiFiles, uiBytes, `${uiFiles.length} files, ${kb(uiBefore)} before compression`, bundle.tree),
    heading("Data", dataNames, dataBytes, "besides the UI", dataList),
  ].join("\n"),
  find: "Find a crate, function or file",
  modules: [...crateModules, ...uiInExe, ...dataNames.map((n) => leaf(n, data.get(n)))],
  maps: [
    [
      "Whole exe",
      [
        { label: "MCS's Rust code", files: ownNames },
        { label: "Other Rust and C code", files: others },
        { label: "UI", files: uiFiles },
        { label: "Data", files: dataNames },
      ],
    ],
    ["MCS's Rust code", ownNames],
    ["UI", uiFiles],
    ...bundle.maps.slice(1),
  ],
  emptyMap: await renderView([], { title, mode: "stat" }),
});
const file = path.join(target, "mcs-exe.html");
fs.writeFileSync(file, html);

const line = (name, bytes) => console.log(`${kb(bytes).padStart(11)}  ${percent(bytes).padStart(6)}  ${name}`);
line("mcs.exe", exeBytes);
line("MCS's Rust code", total(ownNames));
line("other Rust and C code", total(others));
line(`UI (${kb(uiBefore)} before compression)`, uiBytes);
for (const [name, bytes] of data) line(name, bytes);
console.log("\nLargest crates:");
for (const [name, node] of crates.slice(0, 15)) line(name, node.bytes);
console.log(`\n${title}: ${file}`);
if (!values["no-open"]) openReport(file);
