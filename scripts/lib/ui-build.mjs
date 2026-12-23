import { build } from "vite";
import { analyzer } from "vite-bundle-analyzer";
import { languageFiles, sharedFiles } from "./shared-files.mjs";

/** Builds the UI as `npm run build` does, with its manifest, into `outDir`: the analyzer's data. */
export async function buildUi({ root, mode, outDir }) {
  let modules = [];
  await build({
    root,
    mode,
    logLevel: "warn",
    build: { outDir, emptyOutDir: true, manifest: true },
    plugins: [analyzer({ analyzerMode: (m) => (modules = m), summary: false })],
  });
  return modules;
}

/** The modules of an entry of the analyzer's data, with their minified bytes. */
const leaves = (n, dir = "") => {
  const name = dir ? `${dir}/${n.label}` : n.label;
  return n.groups?.length ? n.groups.flatMap((g) => leaves(g, name)) : [[name, n.parsedSize]];
};
export const modulesOf = (m) => m.source.flatMap((s) => leaves(s)).sort((a, b) => b[1] - a[1]);

/** What bundleTree marks in a UI build: `shared` (sharedFiles, or null), `both`, `languages`, `largest`. */
export function uiFacts(outDir, modules) {
  const shared = sharedFiles(outDir);
  return {
    shared,
    both: new Set([...(shared?.files ?? []), ...(shared?.later ?? [])]),
    languages: languageFiles(outDir),
    largest: new Map(modules.map((m) => [m.filename, modulesOf(m)[0]?.[0]])),
  };
}
