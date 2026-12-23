import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

/**
 * What each file of the UI in `uiDir` takes in the exe: file -> bytes. Tauri compresses them (Brotli)
 * into its build folder before it puts them in the exe; they are matched by content. Pages (.html) are
 * changed on the way in, so theirs is what compressing them gives: a few hundred bytes.
 */
export function embeddedUi(targetDir, uiDir) {
  const builds = path.join(targetDir, "release", "build");
  const compressed = new Map();
  for (const crate of fs.readdirSync(builds).filter((d) => d.startsWith("mcs-"))) {
    const dir = path.join(builds, crate, "out", "tauri-codegen-assets");
    if (!fs.existsSync(dir)) continue;
    // Files of earlier builds stay there: only those that match one of this UI's are used.
    for (const f of fs.readdirSync(dir)) {
      const bytes = fs.readFileSync(path.join(dir, f));
      compressed.set(zlib.brotliDecompressSync(bytes).toString("latin1"), bytes.length);
    }
  }
  const files = fs
    .readdirSync(uiDir, { recursive: true })
    .map((f) => f.replaceAll("\\", "/"))
    .filter((f) => !f.startsWith(".vite") && fs.statSync(path.join(uiDir, f)).isFile());
  return new Map(
    files.map((f) => {
      const bytes = fs.readFileSync(path.join(uiDir, f));
      const size = f.endsWith(".html") ? zlib.brotliCompressSync(bytes).length : compressed.get(bytes.toString("latin1"));
      if (size === undefined) throw new Error(`${f} isn't in the exe's build: build again without --no-build`);
      return [f, size];
    }),
  );
}

/** The parts of the exe that aren't code or the UI, in bytes, from its size and the linker's map. */
export function dataParts({ map, exeBytes, codeBytes, uiBytes }) {
  const section = (name) =>
    [...map.matchAll(/^ [0-9a-f]{4}:[0-9a-f]{8} ([0-9a-f]{8})H (\S+)\s+DATA\s*$/gm)].filter((m) => m[2] === name).reduce((n, m) => n + parseInt(m[1], 16), 0);
  const unwind = section(".xdata") + section(".pdata");
  const constants = section(".rdata") - uiBytes;
  return new Map([
    ["Panic clean-up tables", unwind],
    ["Constants: text, lookup tables", constants],
    ["Icons, imports, padding and the rest", exeBytes - codeBytes - uiBytes - unwind - constants],
  ]);
}
