#!/bin/sh
# Checks the installed MCS package: its files are there, Mono's `mcs` still is Mono's, and the
# program's screens are as they should be (scripts/try-screens.mjs, with Node), on a virtual screen with a
# software GPU. For build.yml: sh packaging/linux/test.sh <folder for the pictures>
set -eu
pictures="$1"
for f in LICENSE.txt THIRD-PARTY-NOTICES.txt mcs bin/mcs-convert bin/mcs-flash bin/mcs-mcp; do test -s "/usr/lib/MCS/$f"; done
test -s /usr/share/icons/hicolor/128x128/apps/mcs.png
grep -q '^Exec=mcs-gcs ' /usr/share/applications/MCS.desktop
# Mission Planner runs on Mono, whose C# compiler is /usr/bin/mcs: both must fit on one PC.
if command -v dpkg > /dev/null; then owner=$(dpkg -S /usr/bin/mcs); else owner=$(rpm -qf /usr/bin/mcs); fi
case "$owner" in mono-*) ;; *) echo "/usr/bin/mcs is not Mono's: $owner"; exit 1 ;; esac
mcs --version | grep -i 'mono c# compiler'
mcs-gcs --help | grep '^mcs '
/usr/lib/MCS/bin/mcs-convert --help > /dev/null
/usr/lib/MCS/bin/mcs-flash --help > /dev/null
/usr/lib/MCS/bin/mcs-mcp --help > /dev/null
if ldd /usr/lib/MCS/mcs | grep 'not found'; then exit 1; fi

# Room for MCS's whole window (1600 x 900): in a smaller one some tabs are only in a menu.
timeout 900 xvfb-run -a -s "-screen 0 1920x1080x24" node "$(dirname "$0")/../../scripts/try-screens.mjs" mcs-gcs "$pictures"
