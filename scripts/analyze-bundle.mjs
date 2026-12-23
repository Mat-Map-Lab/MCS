// `npm run analyze`: builds the UI as `npm run build` does and opens an interactive treemap of what is
// in each file (vite-bundle-analyzer). To see what a dependency or an import adds, or why
// `npm run check:bundle` went over. dist/ is left alone.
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

async function report(name, title, files) {
  const file = path.join(outDir, `${name}.html`);
  fs.writeFileSync(file, await renderView(files, { title, mode: "stat" }));
  console.log(`${title}: ${file}`);
  if (values["no-open"]) return;
  const cmd = { win32: "explorer.exe", darwin: "open" }[process.platform] ?? "xdg-open";
  spawn(cmd, [file], { detached: true, stdio: "ignore" })
    .on("error", () => {})
    .unref();
}

/** The modules of a report entry, with their minified bytes. */
const leaves = (n, dir = "") => {
  const name = dir ? `${dir}/${n.label}` : n.label;
  return n.groups?.length ? n.groups.flatMap((g) => leaves(g, name)) : [[name, n.parsedSize]];
};

await report("stats", `MCS bundle (${values.mode})`, modules);
const shared = sharedFiles(outDir);
if (shared) {
  const files = modules.filter((m) => shared.files.includes(m.filename));
  const list = files.flatMap((m) => (m.source.length ? m.source.flatMap((s) => leaves(s)) : [[m.filename, m.parsedSize]]));
  console.log(`\nShared by the recovery page and MCS's own page:`);
  for (const [name, bytes] of list.sort((a, b) => b[1] - a[1])) console.log(`${String(bytes).padStart(8)} B  ${name}`);
  console.log(`\n${shared.lines.join("\n")}`);
  if (shared.later.length) console.log(`also shared, loaded only when needed (not counted): ${shared.later.join(", ")}`);
  await report("shared", "Shared with the recovery page", files);
}
