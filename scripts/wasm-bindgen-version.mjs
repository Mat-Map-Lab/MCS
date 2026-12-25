// The wasm-bindgen of Cargo.lock: `wasm-bindgen-cli` must be the same version (build-web.mjs).
//
//   node scripts/wasm-bindgen-version.mjs [Cargo.lock]
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

export function wasmBindgenVersion(lock) {
  const found = /name = "wasm-bindgen"\r?\nversion = "([^"]+)"/.exec(fs.readFileSync(lock, "utf8"));
  if (!found) throw new Error(`no wasm-bindgen in ${lock}`);
  return found[1];
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  console.log(wasmBindgenVersion(process.argv[2] ?? path.resolve(import.meta.dirname, "../Cargo.lock")));
}
