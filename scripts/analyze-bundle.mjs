// `npm run analyze`: builds the UI as `npm run build` does and opens an interactive treemap of what is
// in each file (vite-bundle-analyzer). To see what a dependency or an import adds, or why
// `npm run check:bundle` went over. dist/ is left alone. A second page is a tree of which file loads which.
//
// In a build with the recovery page (recovery.html) it also lists the code that page shares with MCS's
// own, largest first, and opens a treemap of only that: what could take both pages down.
//
//   npm run analyze                    the desktop app's UI
//   npm run analyze -- --mode web      the web planner (`demo`: the web demo)
//   npm run analyze -- --no-open       only write the reports
//
// Report files, not the analyzer's own server: that one listens on every network interface.
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";
import { build } from "vite";
import { analyzer, renderView } from "vite-bundle-analyzer";
import { bundleTree } from "./lib/bundle-tree.mjs";
import { sharedFiles } from "./lib/shared-files.mjs";

const { values } = parseArgs({ options: { mode: { type: "string", default: "production" }, "no-open": { type: "boolean" } } });
const root = path.resolve(import.meta.dirname, "..");
const outDir = path.join(root, "node_modules", ".cache", "mcs-analyze", values.mode);

let modules = [];
await build({
  root,
  mode: values.mode,
  logLevel: "warn",
  build: { outDir, emptyOutDir: true, manifest: true },
  plugins: [analyzer({ analyzerMode: (m) => (modules = m), summary: false })],
});

function report(name, title, html) {
  const file = path.join(outDir, `${name}.html`);
  fs.writeFileSync(file, html);
  console.log(`${title}: ${file}`);
  if (values["no-open"]) return;
  const cmd = { win32: "explorer.exe", darwin: "open" }[process.platform] ?? "xdg-open";
  spawn(cmd, [file], { detached: true, stdio: "ignore" })
    .on("error", () => {})
    .unref();
}

const treemap = async (name, title, files) => report(name, title, await renderView(files, { title, mode: "stat" }));

/** The modules of a report entry, with their minified bytes. */
const leaves = (n, dir = "") => {
  const name = dir ? `${dir}/${n.label}` : n.label;
  return n.groups?.length ? n.groups.flatMap((g) => leaves(g, name)) : [[name, n.parsedSize]];
};

const modulesOf = (m) => m.source.flatMap((s) => leaves(s)).sort((a, b) => b[1] - a[1]);

await treemap("stats", `MCS bundle (${values.mode})`, modules);
const shared = sharedFiles(outDir);
const largest = new Map(modules.map((m) => [m.filename, modulesOf(m)[0]?.[0]]));
const both = new Set([...(shared?.files ?? []), ...(shared?.later ?? [])]);
const treeTitle = `MCS bundle tree (${values.mode})`;
report("tree", treeTitle, bundleTree(outDir, { title: treeTitle, largest, shared: both }));
if (shared) {
  const files = modules.filter((m) => shared.files.includes(m.filename));
  const list = files.flatMap((m) => (m.source.length ? modulesOf(m) : [[m.filename, m.parsedSize]]));
  console.log(`\nShared by the recovery page and MCS's own page:`);
  for (const [name, bytes] of list.sort((a, b) => b[1] - a[1])) console.log(`${String(bytes).padStart(8)} B  ${name}`);
  console.log(`\n${shared.lines.join("\n")}`);
  if (shared.later.length) console.log(`also shared, loaded only when needed (not counted): ${shared.later.join(", ")}`);
  await treemap("shared", "Shared with the recovery page", files);
}
