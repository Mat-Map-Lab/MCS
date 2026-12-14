// Sets MCS's version everywhere it is kept, for a release (RELEASING.md):
//
//   npm run set-version -- 0.2.0
//
// package.json is the one source: tauri.conf.json reads it ("version": "../package.json"), and
// with it the About dialog, the installer's name and the release link in sitl\NOTICE.txt.
// This script writes it there, in package-lock.json, and in the app crate's Cargo.toml and
// Cargo.lock entry (Cargo can't read package.json). build.yml runs it for a release or nightly,
// and release.yml commits its result to main as the tagged "Version <version>" commit.
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const version = process.argv[2];
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version ?? "")) {
  console.error("usage: npm run set-version -- <major.minor.patch>, e.g. 0.2.0");
  process.exit(1);
}

/** Puts the version after each pattern's match (its first occurrence in the file). */
function edit(rel, ...patterns) {
  const file = path.join(ROOT, rel);
  let text = fs.readFileSync(file, "utf8");
  for (const re of patterns) {
    if (!re.test(text)) throw new Error(`${rel}: no version at ${re}`);
    text = text.replace(re, (_, before) => `${before}${version}"`);
  }
  fs.writeFileSync(file, text);
  console.log(`${rel}: ${version}`);
}

edit("package.json", /^(  "version": ")[^"]+"/m);
// The root's version and packages[""]'s.
edit("package-lock.json", /^(  "version": ")[^"]+"/m, /(\n    "": \{\r?\n      "name": "mcs",\r?\n      "version": ")[^"]+"/);
edit("src-tauri/Cargo.toml", /^(version = ")[^"]+"/m);
edit("src-tauri/Cargo.lock", /(\[\[package\]\]\r?\nname = "mcs"\r?\nversion = ")[^"]+"/);
