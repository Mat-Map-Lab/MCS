# Releasing MCS

A release is built by GitHub Actions (`.github/workflows/release.yml`) when a version tag is
pushed: the Windows installer (with the ArduPilot SITL simulators), the Linux `.deb` and `.rpm`,
the macOS `.dmg`s, and the source of the GPL / LGPL binaries the installer ships. It ends as a **draft** GitHub
Release that you read and publish.

1. **Version:** `npm run set-version -- <version>` (e.g. `0.2.0`) sets it in `package.json`
   (which `src-tauri/tauri.conf.json` reads: the About dialog, the installer's name),
   `package-lock.json`, `src-tauri/Cargo.toml` and `Cargo.lock`. Merge it in a pull request like
   any other change. The release fails if the tag doesn't match them.
2. **Startup time (optional):** `npm run check:startup` on a release build, on your own PC:
   CI runners are too noisy to time startup.
3. **Tag:** on the merged commit of main, `git tag v<version>` and `git push origin v<version>`,
   so MCS's own source is the tagged code. The tag must be `v<version>`: `NOTICE.txt` and the
   About dialog link to `https://github.com/Mat-Map-Lab/MCS/releases/tag/v<version>`.
4. **What the workflow does** (Actions tab, "release"):
   - runs every check of `check.yml`;
   - **Windows:** `node scripts/fetch-sitl.mjs` fetches ArduPilot's current stable SITL builds
     and the Cygwin DLLs they load; `node scripts/fetch-cygwin-sources.mjs` finds, on a Cygwin
     mirror, the package versions whose DLLs are the bundled ones (compared byte for byte,
     Cygwin's rebase undone) and downloads their source packages (checked against the mirror's
     SHA-512); `npm run tauri build` makes the installer, whose `sitl\NOTICE.txt` names them. The
     build fails if it warns "the Cygwin source packages of these DLLs are not recorded".
     `scripts/portable-zip.ps1` packs the same program as a portable zip (`mcs.exe` with the
     licenses and `sitl\` beside it, nothing to install);
   - **Linux** (Ubuntu 22.04, so the packages run on it and newer): `npm run tauri build` with
     `src-tauri/tauri.linux.conf.json` makes the `.deb` and `.rpm`, without simulators;
   - **macOS** (`macos-latest`): `npm run tauri build -- --target <target>` with
     `src-tauri/tauri.macos.conf.json` makes a `.dmg` for Apple Silicon (`aarch64-apple-darwin`)
     and one for Intel (`x86_64-apple-darwin`, cross-compiled), without simulators, signed ad hoc only (no Apple Developer ID, not notarized: users allow it once in
     Privacy & Security, `site/docs/download.md`);
   - attests the installer, the portable zip, the Linux packages and the `.dmg`s
     (`actions/attest-build-provenance`: a signed record of the commit and workflow that built
     each, checked with `gh attestation verify <file> --repo Mat-Map-Lab/MCS`);
   - drafts the GitHub Release for the tag with the installer, the portable zip, the Linux
     packages, the `.dmg`s **and the Cygwin source packages as separate assets**, and notes that link the ArduPilot commit of the
     simulators, followed by the merged pull requests.
5. **Publish:** open the draft (Releases), read the notes, add what users should know, and
   publish it. Screenshots in release notes: only open map sources (Sentinel-2, USGS,
   OpenStreetMap, FAA), never Google or Bing imagery.

The installer contains binaries only, no source code: the source of the GPL / LGPL programs it
ships (the ArduPilot simulators, the Cygwin and GCC runtime libraries) is the ArduPilot commit
the notes and `NOTICE.txt` link (ArduPilot's own repository; we don't archive it) and the
attached Cygwin source packages. **Never delete a release or its source assets** while its
installer may still be passed on: the GPL keeps us responsible for that source.

The website's Download page (`site/`, https://mat-map-lab.github.io/MCS/download) finds a
published release or nightly by itself: nothing to update there.

Publishing a release (not a nightly) also, by itself:
- puts that release's **web planner** on the website at `/MCS/plan/` (`pages.yml` unpacks the
  release's `mcs-web-planner-<version>.zip`; a release without one leaves main's planner there),
  and its **web demo** at `/MCS/demo/` the same way (`mcs-web-demo-<version>.zip`);
- publishes its **container image**, `ghcr.io/mat-map-lab/mcs-planner:<version>` and `:latest`
  (`planner-image.yml`, attested like the packages; `docker/planner.Dockerfile`). The image holds
  only MCS's own `mcs-serve`, the planner and the license texts (`FROM scratch`), so it has no
  third-party source to keep. The first time, make the package public: GitHub, the
  organization's Packages, `mcs-planner`, Package settings, Change visibility.

## Nightly builds
`.github/workflows/nightly.yml` runs at 06:00 UTC (or by hand: Actions, "nightly", Run workflow;
"force" builds even when nothing changed). When main has commits since the `nightly` tag, it
runs every check, builds the same packages as a release (`.github/workflows/build.yml`, which
`release.yml` uses too) as version `<next patch>-nightly.<YYYYMMDD>` (e.g.
`0.1.2-nightly.20261207`; nothing is committed), moves the `nightly` tag to that commit and
replaces the files of the **`nightly` prerelease** (one, rolling), attested like a release's. A nightly's `NOTICE.txt`
and About dialog link to `releases/tag/nightly`, so its Cygwin source packages go there too.
Only the current nightly is offered, so only its source is kept: the previous night's binaries
and source packages are removed together. Nothing to do by hand (don't remove the current
`.tar.*` assets); a failed night leaves the previous nightly, with its source, in place.

## When the workflow fails
- **A Cygwin DLL matches no version on the mirrors** (mirrors drop old versions): get that source
  package from the [Cygwin Time Machine](http://www.crouchingtiger.com/cygwin-time-machine/),
  build on your own PC (below) and attach it by hand.
- **Fix and retry:** fix it on main, delete the tag (`git push --delete origin v<version>`,
  `git tag -d v<version>`; never once its release is published) and the draft, then tag again.

## Building on your own PC
`npm run tauri build`. On Windows: first `node scripts/fetch-sitl.mjs --update` (read the
`src-tauri/sitl-bundle/NOTICE.txt` it writes: it is what ships) and
`node scripts/fetch-cygwin-sources.mjs` (run it again after every `--update`); the installer is in
`src-tauri/target/release/bundle/nsis/`, the source packages in
`src-tauri/target/release/bundle/third-party-source/`. On Linux, install the packages in
`.github/actions/linux-deps/action.yml` first; the packages are in
`src-tauri/target/release/bundle/deb/` and `rpm/`. On macOS (Xcode command line tools):
`npm run tauri build` makes the `.dmg` for your Mac in `src-tauri/target/release/bundle/dmg/`;
for the other one, `rustup target add <target>` and `npm run tauri build -- --target <target>`
(in `src-tauri/target/<target>/release/bundle/dmg/`).
