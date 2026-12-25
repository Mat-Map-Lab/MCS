#!/bin/sh
# Checks the installed MCS package: its files are there, Mono's `mcs` still is Mono's, and the
# program draws its window, on a virtual screen with a software GPU. Its own files go to a new folder.
# For build.yml: sh packaging/linux/test.sh <picture to write>
set -eu
shot="$1"
for f in LICENSE.txt THIRD-PARTY-NOTICES.txt mcs bin/mcs-convert bin/mcs-flash; do test -s "/usr/lib/MCS/$f"; done
test -s /usr/share/icons/hicolor/128x128/apps/mcs.png
grep -q '^Exec=mcs-gcs ' /usr/share/applications/MCS.desktop
# Mission Planner runs on Mono, whose C# compiler is /usr/bin/mcs: both must fit on one PC.
if command -v dpkg > /dev/null; then owner=$(dpkg -S /usr/bin/mcs); else owner=$(rpm -qf /usr/bin/mcs); fi
case "$owner" in mono-*) ;; *) echo "/usr/bin/mcs is not Mono's: $owner"; exit 1 ;; esac
mcs --version | grep -i 'mono c# compiler'
mcs-gcs --help | grep '^mcs '
/usr/lib/MCS/bin/mcs-convert --help > /dev/null
/usr/lib/MCS/bin/mcs-flash --help > /dev/null
if ldd /usr/lib/MCS/mcs | grep 'not found'; then exit 1; fi

dir=$(mktemp -d)
echo '{"state":"off"}' > "$dir/network.json"
export MCS_DATA_DIR="$dir/data" MCS_NETWORK_FILE="$dir/network.json" MCS_NATIVE_LAYOUT="$dir/layout.json" \
  MCS_NATIVE_SETTINGS="$dir/settings.json" MCS_NATIVE_LOG="$dir/app.log" MCS_LOGIC_FILE="$dir/logic.json" MCS_SERVICES_DIR="$dir/services"
rm -f "$shot"
timeout 120 xvfb-run -a -s "-screen 0 1280x800x24" mcs-gcs --fake-tiles --screen flight --screenshot "$shot" || { echo "it ended with $?"; cat "$dir/app.log"; exit 1; }
# A window that stayed empty makes a picture of a few kB.
size=$(stat -c %s "$shot" || echo 0)
[ "$size" -gt 20000 ] || { echo "the picture is empty ($size bytes)"; cat "$dir/app.log"; exit 1; }
# Its symbols come from DejaVu Sans, which the package depends on.
if grep 'DejaVu Sans is not installed' "$dir/app.log"; then exit 1; fi
echo "It starts: a picture of $size bytes"
