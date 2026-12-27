// What the About dialog says of the commit a build is made from, as the environment `cargo build` gets
// (src/about.rs). Empty when this isn't a git checkout: "commit unknown".
import { execFileSync } from "node:child_process";

export function commitStamp(root) {
  const git = (...a) => {
    try {
      return execFileSync("git", a, { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
    } catch {
      return "";
    }
  };
  const commit = process.env.MCS_COMMIT || git("rev-parse", "HEAD");
  if (!commit) return {};
  const date = git("log", "-1", "--format=%cs", commit);
  // CI writes the version into Cargo.toml before it builds (scripts/set-version.mjs): no change of anybody's.
  const changed = !process.env.CI && git("status", "--porcelain", "--untracked-files=no") !== "";
  return { MCS_COMMIT: commit, ...(date && { MCS_COMMIT_DATE: date }), ...(changed && { MCS_LOCAL_CHANGES: "1" }) };
}
