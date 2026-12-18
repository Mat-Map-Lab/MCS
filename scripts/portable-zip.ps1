# Packs the portable Windows build after `npm run tauri build` (release.yml; RELEASING.md):
# src-tauri/target/release/bundle/portable/MCS_<version>_x64-portable.zip, one folder holding
# mcs.exe and what the installer puts beside it, as `bundle.resources` in tauri.conf.json:
# LICENSE.txt, THIRD-PARTY-NOTICES.txt (they must ship with every copy), sitl\ (the bundled
# simulators, found in the exe's own folder) and bin\ (the command-line tools mcs-convert and mcs-flash, scripts/build-tools.mjs). Like the installer: binaries only, no source.
# Also mcs-policy.json (mcs-net's policy.rs): the portable build starts offline (RFC #148), which
# the user may change; an administrator may edit the file to set or lock more.
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$version = (Get-Content (Join-Path $root "package.json") -Raw | ConvertFrom-Json).version
$release = Join-Path $root "src-tauri\target\release"
$name = "MCS_${version}_x64-portable"
$out = Join-Path $release "bundle\portable"
$stage = Join-Path $out $name

if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory $stage | Out-Null
Copy-Item (Join-Path $release "mcs.exe") $stage
Copy-Item (Join-Path $root "LICENSE") (Join-Path $stage "LICENSE.txt")
Copy-Item (Join-Path $root "THIRD-PARTY-NOTICES.txt") $stage
Copy-Item (Join-Path $root "src-tauri\sitl-bundle") (Join-Path $stage "sitl") -Recurse
Copy-Item (Join-Path $root "src-tauri\bin-bundle") (Join-Path $stage "bin") -Recurse
# UTF-8 without a BOM (Set-Content -Encoding utf8 adds one in Windows PowerShell).
$policy = '{ "network": { "value": "off", "locked": false } }' + "`n"
[IO.File]::WriteAllText((Join-Path $stage "mcs-policy.json"), $policy, (New-Object Text.UTF8Encoding $false))
Compress-Archive -Path $stage -DestinationPath (Join-Path $out "$name.zip")
Remove-Item $stage -Recurse -Force
Get-Item (Join-Path $out "$name.zip") | ForEach-Object { "$($_.Name): $([math]::Round($_.Length / 1MB, 1)) MB" }
