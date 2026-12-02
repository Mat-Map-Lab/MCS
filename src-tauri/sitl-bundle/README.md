ArduPilot SITL simulators shipped inside the MCS installer (installed as `$INSTDIR\sitl`).

Filled by `scripts/fetch-sitl.mjs` before every `npm run tauri build`; everything here except
this file is git-ignored. `node scripts/fetch-sitl.mjs --update` fetches the current stable again.
