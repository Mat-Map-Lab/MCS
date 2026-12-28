---
name: mcs-packaging
description: "Use when changing the installer, the portable zip, the Linux / macOS packages, the bundled ArduPilot SITL simulators, licenses, third-party notices, a dependency, or the release / nightly workflows; also when SITL start / stop code changes."
---

# Packages, simulators, licenses

## Licenses
- MCS is **GPL-3.0-or-later** (`LICENSE`; `license` in every `Cargo.toml`). Every dependency's license
  must be compatible with it.
- **License texts are never written from memory.** `LICENSE` and `licenses/` are the official files
  (gnu.org, GCC); `CONTRIBUTING.md` quotes the optional DCO from developercertificate.org.
- `THIRD-PARTY-NOTICES.txt` is generated from the dependencies' own license files by
  `node scripts/third-party-notices.mjs` (every platform's crates); `--check` is a CI job. A crate
  published without a license file gets one from `licenses/third-party/` (text from its exact source
  commit, recorded in `licenses/third-party/sources.json` with the versions it covers).

## Packages
`node scripts/package.mjs [nsis|portable|deb|rpm|dmg]` builds the `dist` profile and makes this system's
packages in `target/package/`. Each has `LICENSE.txt`, `THIRD-PARTY-NOTICES.txt` and the command-line
tools (`mcs-firmware`). Don't build them to check a change: a PR that touches packaging has them built
by `.github/workflows/build.yml`. The version is `Cargo.toml`'s (`scripts/set-version.mjs`).
- **Windows installer** (`packaging/windows/installer.nsi`, our own NSIS script). It upgrades the
  earlier Tauri-made MCS in place: uninstall entry, registry keys, folders, shortcuts, the
  `.mission` type and app id must not change, or a PC ends up with two. `%LOCALAPPDATA%\MCS` holds the
  user's data: never delete it whole, nor `%LOCALAPPDATA%\com.mcs.app` (the earlier app's settings).
- The "Map and terrain data" page records `Software\MCS` `DataFolder` (`mcs-map-data`).
- **No map tiles or terrain** (user decision).
- **Portable zip:** starts offline (`mcs-policy.json`).
- **Linux** (.deb, .rpm; `[package.metadata]` in `Cargo.toml`; no AppImage): the program is
  `/usr/lib/MCS/mcs`, its command `mcs-gcs`, because `/usr/bin/mcs` is Mono's C# compiler: a package must
  never own that file. `packaging/linux/test.sh` tries an installed one in CI.
- **What a package shows** is checked in CI by `scripts/try-screens.mjs` (texts, not pixels): a screen, title
  or default panel renamed in the app is renamed there too. It also runs on a local build.
- **macOS** (a .dmg per CPU, ad hoc signed): builds are paused for now.
- Linux and macOS packages have no simulators, so no source packages.

## Bundled SITL (Windows)
- Stable ArduPlane / ArduCopter / ArduRover, fetched by `scripts/fetch-sitl.mjs` into
  `packaging/sitl-bundle/` (git-ignored), installed as `sitl\`. Only the five 64-bit Cygwin DLLs they load
  (`DLLS` in the script and in `crates/mcs-sitl/src/lib.rs`).
- The script writes `VERSION.txt` and `NOTICE.txt` (each file's license, and where its source is).
  **No source code goes in the installer:** `scripts/fetch-cygwin-sources.mjs` finds the matching Cygwin
  source packages, attached to the release and never deleted; ArduPilot's source is its commit.
- The app copies the bundled programs first (`crates/ui/mcs-services/src/sim/runner.rs`), or takes the user's own build.
  **SITL must die with MCS:** it runs in a kill-on-close Windows job object.

## Releases
`RELEASING.md` has the steps; where they differ, the workflows are the truth:
`.github/workflows/release.yml` (one Run workflow) uses `build.yml`; `nightly.yml` keeps one rolling
prerelease. Both attest the packages. Two repository variables hold back the browser build:
`WEB_RELEASE` (a tag or `latest`; unset, the website keeps 0.10.0's planner and demo, `pages.yml`) and
`PUBLISH_PLANNER_IMAGE` (`true` publishes the planner's container, `planner-image.yml`). `site/` only links them. Never publish, tag or run a release
yourself unless the user asks.
