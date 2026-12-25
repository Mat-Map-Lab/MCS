#!/bin/sh
# Tests a Linux package as somebody who has MCS 0.10.0, the last with the old program, updates to it:
# it replaces it, leaves nothing of it behind and keeps the user's files; then Mono installs beside
# it, and MCS shows what it should (test.sh; needs Node). Only for a throwaway container, as root (build.yml):
#   sh packaging/linux/test-upgrade.sh <new .deb or .rpm> <folder for the pictures>
set -eu
new="$1" pictures="$2"
here=$(dirname "$0")
[ -f /.dockerenv ] || { echo "only for a container: it installs and replaces MCS"; exit 1; }
release=https://github.com/Mat-Map-Lab/MCS/releases/download/v0.10.0
case "$new" in
  *.deb)
    old=MCS_0.10.0_amd64.deb sum=c5305b663d5e10b1494ba0d4fc7f03cb9a621a6e7358340ece5ca7b12abeebf6
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    add() { apt-get install -y -qq "$@" > /tmp/install.log 2>&1 || { tail -30 /tmp/install.log; exit 1; }; }
    owned() { dpkg -L mcs; }
    version() { dpkg-query -W -f '${Version}' mcs; }
    older() { dpkg --compare-versions "$1" lt "$2"; }
    add curl ca-certificates xvfb xauth
    mono="mono-mcs"
    ;;
  *.rpm)
    old=MCS-0.10.0-1.x86_64.rpm sum=4caa6420b2bd660e26e3e3e1f378daacfaaeb6a0ed372fa4be3e391d1d53cbfa
    add() { dnf install -y -q "$@" > /tmp/install.log 2>&1 || { tail -30 /tmp/install.log; exit 1; }; }
    owned() { rpm -ql mcs; }
    version() { rpm -q --qf '%{VERSION}' mcs; }
    older() { [ "$(rpm --eval "%{lua:print(rpm.vercmp('$1', '$2'))}")" = -1 ]; }
    add xorg-x11-server-Xvfb xauth mesa-vulkan-drivers
    mono="mono-core"
    ;;
esac
curl -sfL -o "/tmp/$old" "$release/$old"
echo "$sum  /tmp/$old" | sha256sum -c -
add "/tmp/$old"
echo "before: $(version)"
owned | while read -r f; do [ -d "$f" ] || echo "$f"; done > /tmp/old-files
test -x /usr/bin/mcs
mine="$HOME/.local/share/MCS/plan.mission $HOME/.local/share/com.mcs.app/localstorage/mine"
for f in $mine; do mkdir -p "$(dirname "$f")"; echo "kept" > "$f"; done

add "$new"
now=$(version)
echo "after: $now"
older 0.10.0 "$now" || { echo "not newer than 0.10.0"; exit 1; }
# A prerelease or nightly is older than its release, so the release updates it.
case "$now" in *'~'*) older "$now" "${now%%'~'*}" || { echo "not older than its release"; exit 1; } ;; esac
owned > /tmp/new-files
while read -r f; do
  if [ -e "$f" ] && ! grep -qxF "$f" /tmp/new-files; then echo "left behind: $f"; exit 1; fi
done < /tmp/old-files
[ ! -e /usr/lib/MCS/gstreamer-1.0 ] || { echo "left behind: /usr/lib/MCS/gstreamer-1.0"; exit 1; }
[ "$(find /usr/share/applications -iname '*mcs*' | wc -l)" = 1 ] || { echo "not one entry in the apps menu"; exit 1; }
# A launcher pinned before is this file's name.
test -f /usr/share/applications/MCS.desktop
for f in $mine; do [ "$(cat "$f")" = kept ] || { echo "changed: $f"; exit 1; }; done

add "$mono"
sh "$here/test.sh" "$pictures"
