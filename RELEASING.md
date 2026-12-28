# Releasing MCS

A release is one step: **Actions, "release", Run workflow** (on main). GitHub Actions
(`.github/workflows/release.yml`) builds the Windows installer and portable zip (with the ArduPilot
SITL simulators), the Linux `.deb` and `.rpm`, and the source of the GPL / LGPL binaries they ship;
installs and starts each; commits the version to main, tags it and publishes the GitHub Release. No
pull request, no tag or draft by hand: you look again only if it fails.

1. **Run it:** Actions, "release", Run workflow, branch main (or
   `gh workflow run release.yml -f bump=minor`):
   - **bump**: `minor` (0.5.0 → 0.6.0), `patch` (→ 0.5.1) or `major` (→ 1.0.0), from
     `Cargo.toml`'s version;
   - **version** (optional): exactly this one instead, e.g. `0.6.0`; one with a suffix
     (`0.6.0-rc.1`) is published as a prerelease, and the next bump releases `0.6.0`;
   - **highlights** (optional): what users should know, put above the notes (one line in the
     form; edit the published release to add more);
   - **dry run**: build everything and write the notes, publish nothing (the packages are the
     run's artifacts). It may run on any branch.
2. **What the workflow does:**
   - checks the version (never older than main's, not already tagged);
   - checks that every text is translated (`node scripts/i18n.mjs --check`): one missing fails it;
   - runs every check of `check.yml`, unless main's head already passed it (every push to main
     runs it; one still running is waited for);
   - builds the packages with `build.yml` as that version (`node scripts/set-version.mjs`), from
     main's head when you pressed the button. `scripts/package.mjs` makes them all: MCS built with
     Cargo's `dist` profile, the license texts, and the command-line tools `mcs-convert`,
     `mcs-flash` and `mcs-mcp` in `bin/` (`scripts/build-tools.mjs`);
   - **Windows:** `node scripts/fetch-sitl.mjs` fetches ArduPilot's current stable SITL builds
     and the Cygwin DLLs they load; `node scripts/fetch-cygwin-sources.mjs` finds, on a Cygwin
     mirror, the package versions whose DLLs are the bundled ones (compared byte for byte,
     Cygwin's rebase undone) and downloads their source packages (checked against the mirror's
     SHA-512). The installer is `packaging/windows/installer.nsi`; the portable zip holds the same
     files, nothing to install, and starts offline. The build fails if it warns "the Cygwin source
     packages of these DLLs are not recorded";
   - **Linux** (Ubuntu 22.04, so the packages run on it and newer): the `.deb` and `.rpm`, without
     simulators. Their command is `mcs-gcs`: `/usr/bin/mcs` is Mono's C# compiler, which Mission
     Planner's users have;
   - **macOS:** CI builds and tests are temporarily paused; releases do not include `.dmg`s;
   - tests the packages, on GitHub only. Windows (`packaging/windows/test.ps1`): 0.10.0, the last
     release with the old installer, then the new one over it: one MCS stays, with the user's files
     untouched; it uninstalls; the portable one runs too. Linux
     (`packaging/linux/test.sh`, `test-upgrade.sh`): both packages update 0.10.0 with nothing left
     behind and install beside Mono, on Ubuntu and Fedora. Each is then looked at
     (`scripts/try-screens.mjs`): every screen by its texts, a vehicle, a plan and a log, on Windows also
     the bundled simulator; a missing text, a panel that stopped working, a symbol no font has or an
     error in the log fails it.
     The pictures of the windows and their texts are the run's artifacts. A failure stops the release here, like a
     failed build; dry runs, nightlies and pull requests that change the packaging test too;
   - attests the installer, the portable zip, the Linux packages and the web planner and demo
     (`actions/attest-build-provenance`: a signed record of the commit and workflow that built
     each, checked with `gh attestation verify <file> --repo Mat-Map-Lab/MCS`);
   - only when everything built: commits "Version <version>" (`scripts/set-version.mjs`) on top of
     the commit it built and tags that `v<version>`, so MCS's own source is the tagged code; then
     merges it into main (a fast-forward, or a merge if main moved during the build);
   - publishes the GitHub Release for the tag with the installer, the portable zip, the Linux
     packages, the web planner and demo (`mcs-web-*.zip`) **and the Cygwin source packages as separate assets**,
     and notes that link the ArduPilot commit of the simulators, followed by the merged pull
     requests.

   The tag must be `v<version>` (the workflow makes it so): `NOTICE.txt` and the About dialog
   link to `https://github.com/Mat-Map-Lab/MCS/releases/tag/v<version>`. Screenshots in release
   notes: only open map sources (Sentinel-2, USGS, OpenStreetMap, FAA), never Google or Bing
   imagery.

The installer contains binaries only, no source code: the source of the GPL / LGPL programs it
ships (the ArduPilot simulators, the Cygwin and GCC runtime libraries) is the ArduPilot commit
the notes and `NOTICE.txt` link (ArduPilot's own repository; we don't archive it) and the
attached Cygwin source packages. **Never delete a release or its source assets** while its
installer may still be passed on: the GPL keeps us responsible for that source.

The website's Download page (`site/`, https://mat-map-lab.github.io/MCS/download) finds a
published release or nightly by itself: nothing to update there.

A release carries the web planner and the web demo (`build.yml`, `scripts/build-web.mjs`). Publishing
one (not a prerelease) also publishes the website as it is in that release (`pages.yml`). Which
release's planner and demo it shows is the repository variable `WEB_RELEASE`: a tag, or `latest`
(set since 2026-12-27); unset, 0.10.0's.
`planner-image.yml` builds and tests the web planner's container image; it publishes it only when the
repository variable `PUBLISH_PLANNER_IMAGE` is `true`.

## Nightly builds

`.github/workflows/nightly.yml` runs at 08:00 UTC (03:00 Eastern Standard Time / 04:00 Eastern
Daylight Time), or by hand: Actions, "nightly", Run workflow; "force" builds even when nothing
changed. When main has commits since the `nightly` tag, it runs every check, builds the same
packages as a release (`.github/workflows/build.yml`, which `release.yml` uses too) as version
`<next patch>-nightly.<YYYYMMDD>` (e.g.
`0.1.2-nightly.20261207`; nothing is committed), moves the `nightly` tag to that commit and
replaces the files of the **`nightly` prerelease** (one, rolling), attested like a release's. A nightly's `NOTICE.txt`
and About dialog link to `releases/tag/nightly`, so its Cygwin source packages go there too.
Only the current nightly is offered, so only its source is kept: the previous night's binaries
and source packages are removed together. Nothing to do by hand (don't remove the current
`.tar.*` assets); a failed night leaves the previous nightly, with its source, in place.

## When the workflow fails

- **Before "Commit the version, tag, publish"** (the checks, a build): nothing was committed,
  tagged or published. Fix it on main and run the release again.
- **In "Commit the version, tag, publish"**: Re-run failed jobs. It finds the tag it made and
  goes on from there (merging into main, uploading what is missing). If main's version files
  changed during the build so the version doesn't merge, it says so: run
  `node scripts/set-version.mjs <version>` on main in a pull request, then re-run.
- **A Cygwin DLL matches no version on the mirrors** (mirrors drop old versions): get that source
  package from the [Cygwin Time Machine](http://www.crouchingtiger.com/cygwin-time-machine/),
  build on your own PC (below), and tag and publish that release by hand with it attached.
- Never delete a tag or a release once it is published.

## One-time setup: the release app

The workflow pushes to main and publishes with a GitHub App's token: the workflow's own token
can't push past main's required `check`, and a release it published wouldn't start `pages.yml`
(GitHub starts no workflows for it).

1. Organization settings, Developer settings, GitHub Apps, New GitHub App: any name (e.g.
   "MCS release"), no webhook, repository permission **Contents: Read and write**, only on
   this account. Install it on the MCS repository only.
2. In the app: note its **Client ID**; Generate a private key (a `.pem` file).
3. The repository's Settings, Secrets and variables, Actions: the variable
   `RELEASE_APP_CLIENT_ID` (the Client ID) and the secret `RELEASE_APP_PRIVATE_KEY` (the whole
   `.pem` file). Delete the `.pem` from your PC.
4. Let the app past main's protection: Settings, Rules, Rulesets, a ruleset for the default
   branch that requires the status check `check` (in place of the classic branch protection
   rule), with the app in its **Bypass list**. Its pushes are only the version commit and its
   merge.

A dry run needs none of this.

## Building on your own PC

`node scripts/package.mjs` makes this PC's packages, in `target/package/`. On Windows: first
`node scripts/fetch-sitl.mjs --update` (read the `packaging/sitl-bundle/NOTICE.txt` it writes: it is
what ships) and `node scripts/fetch-cygwin-sources.mjs` (run it again after every `--update`; the
source packages are in `target/package/third-party-source/`). On every system it also builds the page
MCS serves to browsers, which needs `rustup target add wasm32-unknown-unknown` and
`cargo install --locked "wasm-bindgen-cli@$(node scripts/wasm-bindgen-version.mjs)"`. NSIS is downloaded once, its SHA-256
checked. On Linux, install the packages in `.github/actions/linux-deps/action.yml` and
`cargo install cargo-deb cargo-generate-rpm` first. On macOS (Xcode command line tools) it makes the
`.dmg` for your Mac; for the other one, `rustup target add <target>` and
`node scripts/package.mjs dmg --target <target>` (in `target/<target>/package/dmg/`).

A pull request that changes the packaging builds and tests every package on GitHub, so building them
yourself is rarely needed.
