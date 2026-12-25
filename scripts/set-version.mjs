// Sets MCS's version, for a release (RELEASING.md): node scripts/set-version.mjs 0.11.0
// `next`: a prerelease of the next patch (0.10.0 -> 0.10.1-pr), for packages only tried (build.yml).
// Cargo.toml is the one source (the About window, the installer's name and the release link in
// sitl\NOTICE.txt read it); Cargo.lock repeats it.
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const now = fs.readFileSync(path.join(ROOT, "Cargo.toml"), "utf8").match(/^version = "(\d+)\.(\d+)\.(\d+)/m);
const version = process.argv[2] === "next" ? `${now[1]}.${now[2]}.${Number(now[3]) + 1}-pr` : process.argv[2];
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version ?? "")) {
  console.error("usage: node scripts/set-version.mjs <major.minor.patch>, e.g. 0.2.0");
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

edit("Cargo.toml", /^(version = ")[^"]+"/m);
edit("Cargo.lock", /(\[\[package\]\]\r?\nname = "mcs"\r?\nversion = ")[^"]+"/);
