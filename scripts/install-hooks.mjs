// Run by `npm install` / `npm ci` (the "prepare" script): points git at .githooks/, whose
// pre-commit formats the files being committed (scripts/format.mjs). Never fails the install:
// outside a git checkout (the Docker build) it does nothing, and a hooks path someone set for
// their own hooks is left alone.
import { execFileSync } from "node:child_process";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const git = (...a) => execFileSync("git", a, { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();

try {
  if (git("rev-parse", "--is-inside-work-tree") !== "true") process.exit(0);
  let current = "";
  try {
    current = git("config", "--get", "core.hooksPath");
  } catch {
    // Not set.
  }
  if (!current) git("config", "core.hooksPath", ".githooks");
  else if (current !== ".githooks") console.warn(`install-hooks: core.hooksPath is ${current}; MCS's .githooks/pre-commit (formatting) is not installed.`);
} catch {
  // No git, or not a checkout.
}
