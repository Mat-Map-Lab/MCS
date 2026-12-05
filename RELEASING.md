# Releasing MCS

Steps for publishing an installer. The license notices are generated; the release must still
meet the obligations of the GPL for the programs it ships, which these steps cover.

1. **Version:** set the same version in `package.json`, `src-tauri/Cargo.toml` and
   `src-tauri/tauri.conf.json`.
2. **Simulators:** `node scripts/fetch-sitl.mjs --update` fetches ArduPilot's current stable
   SITL builds and the Cygwin DLLs they load, and rewrites `src-tauri/sitl-bundle/NOTICE.txt`
   (ArduPilot commit, Cygwin version, links to the source). Read the notice: it is what ships.
3. **Cygwin source:** `node scripts/fetch-cygwin-sources.mjs` finds, on a Cygwin mirror, the
   package versions whose DLLs are the bundled ones (compared byte for byte, Cygwin's rebase
   undone) and downloads their source packages (checked against the mirror's SHA-512) to
   `src-tauri/target/release/bundle/third-party-source/`. It records them in
   `sitl-bundle/cygwin-sources.json`, from which the build names them in `NOTICE.txt`. Run it
   again after every `--update`. If a DLL matches no version on the mirror (mirrors drop old
   versions), get that source package from the
   [Cygwin Time Machine](http://www.crouchingtiger.com/cygwin-time-machine/) instead.
4. **Checks:** `npm run check` (includes the third-party notices check), and on a release build
   `npm run check:startup`.
5. **Build:** `npm run tauri build`. It must not warn "the Cygwin source packages of these DLLs
   are not recorded". The installer is in `src-tauri/target/release/bundle/nsis/` and installs
   `LICENSE.txt`, `THIRD-PARTY-NOTICES.txt` and `sitl\NOTICE.txt` with the program. **It contains
   binaries only, no source code:** the source of the GPL / LGPL programs it ships (the ArduPilot
   simulators, the Cygwin and GCC runtime libraries) is available as in step 6, and `NOTICE.txt`
   and the About dialog link to it.
6. **Publish:** tag the release commit and publish the tag (`git tag v<version>`,
   `git push origin v<version>`), so MCS's own source is the tagged code. Then create the GitHub
   Release for that tag with the installer **and the Cygwin source packages as separate assets**:

   ```sh
   # Git Bash (PowerShell would pass the * through unexpanded)
   gh release create v<version> --verify-tag --title "MCS <version>" --notes-file <notes> \
     src-tauri/target/release/bundle/nsis/MCS_<version>_x64-setup.exe \
     src-tauri/target/release/bundle/third-party-source/*
   ```

   The tag must be `v<version>` (the version in step 1): `NOTICE.txt` and the About dialog link
   to `https://github.com/Mat-Map-Lab/MCS/releases/tag/v<version>`. In the release notes, say
   where the source of the bundled simulators is: the ArduPilot commit URL from `NOTICE.txt`
   (ArduPilot's own repository; we don't archive it) and the attached Cygwin source packages.
   **Never delete a release or its source assets** while its installer may still be passed on:
   the GPL keeps us responsible for that source.
7. **Screenshots** in release notes: only open map sources (Sentinel-2, USGS, OpenStreetMap,
   FAA), never Google or Bing imagery.
