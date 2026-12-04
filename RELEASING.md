# Releasing MCS

Steps for publishing an installer. The license notices are generated; the release must still
meet the obligations of the GPL for the programs it ships, which these steps cover.

1. **Version:** set the same version in `package.json`, `src-tauri/Cargo.toml` and
   `src-tauri/tauri.conf.json`.
2. **Simulators:** `node scripts/fetch-sitl.mjs --update` fetches ArduPilot's current stable
   SITL builds and rewrites `src-tauri/sitl-bundle/NOTICE.txt` (ArduPilot commit, Cygwin and
   gettext versions read from the binaries). Read the notice: it is what ships.
3. **Checks:** `npm run check` (includes the third-party notices check), and on a release build
   `npm run check:startup`.
4. **Build:** `npm run tauri build`. The installer is in `src-tauri/target/release/bundle/nsis/`
   and installs `LICENSE.txt`, `THIRD-PARTY-NOTICES.txt` and `sitl\NOTICE.txt` with the program.
5. **Source for the shipped binaries.** The installer contains GPL / LGPL programs built by
   others (the ArduPilot simulators and the Cygwin and GCC runtime libraries). The GPL makes
   whoever distributes them responsible for their source staying available, even when it is
   hosted by someone else. With each release, attach (or keep in a place you control):
   - the ArduPilot source at the commit in `NOTICE.txt`, with its submodules
     (`git clone https://github.com/ArduPilot/ardupilot`, `git checkout <commit>`,
     `git submodule update --init --recursive`, then archive the folder);
   - the Cygwin source packages for the bundled DLLs, from any Cygwin mirror
     (`x86_64/release/<package>/<package>-<version>-src.tar.xz`): `cygwin`, `gcc`, `libiconv`,
     `gettext`, at the versions installed with the binaries.
6. **MCS's own source:** tag the release commit (`v<version>`) and publish the tag, so the
   installer's source is the tagged code.
7. **Screenshots** in release notes: only open map sources (Sentinel-2, USGS, OpenStreetMap,
   FAA), never Google or Bing imagery.
