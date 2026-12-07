---
name: mcs-packaging
description: "Use when changing the installer, the Linux packages, the bundled ArduPilot SITL simulators, licenses, third-party notices, a dependency's license, or the release / nightly workflows; also when SITL start / stop code changes."
---

# Installer, simulators, licenses

## Licenses
- MCS is **GPL-3.0-or-later** (`LICENSE`; `license` in `package.json` and every `Cargo.toml`).
- **License texts are never written from memory.** `LICENSE` and `licenses/` are the official
  files (gnu.org; GCC's COPYING.RUNTIME and libquadmath COPYING.LIB); `CONTRIBUTING.md` quotes the
  (optional) DCO from developercertificate.org. Fetch a new text from its official source.
- `THIRD-PARTY-NOTICES.txt` is generated from the dependencies' own license files by
  `scripts/third-party-notices.mjs` (Windows and Linux crates); `npm run check:notices` fails when a dependency changed:
  run the script. A package published without a license file gets one from
  `licenses/third-party/` (text from its exact source commit, recorded in `sources.json` with the
  versions it covers; a new version is reported missing until rechecked).
- Every dependency's license must be compatible with GPL-3.0-or-later.

## Installer
NSIS (`bundle.windows.nsis` in `src-tauri/tauri.conf.json`): install mode `both` (just me →
%LOCALAPPDATA%\MCS, all users → Program Files). `src-tauri/installer-hooks.nsh` adds the "Map
and terrain data" folder page (after the files are installed: hooks can only add a page at
`NSIS_HOOK_PREFINISHPAGE`) and records it in SHCTX `Software\MCS` `DataFolder`; written against
tauri-cli 2.13's installer.nsi, recheck on upgrade. It ships `LICENSE.txt` and
`THIRD-PARTY-NOTICES.txt` beside mcs.exe (`bundle.resources`). **No map tiles or terrain** (user
decision; providers' terms). **WebView2 is NOT included** (`webviewInstallMode:
embedBootstrapper`: setup downloads it if the PC lacks it, so the installer needs internet on
such a PC). A true offline installer (`offlineInstaller`, ~130 MB more) may be wanted later for
air-gapped PCs; the user decided against it for now.

## Linux packages
`.deb` / `.rpm` (`src-tauri/tauri.linux.conf.json`), built on Ubuntu 22.04. **No simulators**,
so no source packages. No AppImage (it bundles LGPL GTK / WebKitGTK: we'd owe the source).

## Bundled SITL
The stable ArduPlane / ArduCopter / ArduRover SITL ship as resources (`src-tauri/sitl-bundle/`
→ `$INSTDIR\sitl`), fetched by `scripts/fetch-sitl.mjs` in `beforeBuildCommand` (git-ignored;
ArduPilot publishes Windows SITL only for current stable / beta / master). Only the five 64-bit
Cygwin DLLs the simulators load are taken (`DLLS` in the script and in `sitl.rs`; the server's
32-bit ones are never used). The script also writes `VERSION.txt` (version and ArduPilot commit
per program; `vite.config.ts` reads the commit for the About dialog) and `sitl\NOTICE.txt`
(each file's license, and where its source is: the ArduPilot commit URL, and this version's
GitHub Release for the Cygwin source packages, named from `cygwin-sources.json`), and copies the
texts in `licenses/` beside it. **No source code goes in the installer.**
`scripts/fetch-cygwin-sources.mjs` (release step) finds the Cygwin packages whose DLLs match the
bundled ones and downloads their source to attach to the release.
`src-tauri/crates/mcs-vehicle/src/sitl.rs` copies the bundled binaries first (`with_bundled`), takes
a user's own build (`SitlOptions.custom_binary`) and extra arguments (`extra_args`).
**SITL must die with MCS:** it runs in a kill-on-close Windows job object.

## Releases
`RELEASING.md`: a tag `v<version>` runs `release.yml` (a draft GitHub Release); nightlies:
`nightly.yml`, one rolling `nightly` prerelease (user decision, 2026-12-07). The source of the
shipped GPL / LGPL binaries stays available: the Cygwin source packages are assets of the
release the notice links to, never deleted (nightly: with it); ArduPilot's: its
commit, not archived (user decision, 2026-12-04).
