#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Installs the shell. BIN is the program, as packaging/build.sh or cargo build --release left it.
#   BIN=target/release/pshell DESTDIR=/tmp/pkg PREFIX=/usr PAM=common-auth packaging/install.sh
# PAM names the system's own login stack: common-auth (Debian), system-auth (Arch, Fedora),
# base-auth (Alpine). Left out, it is picked from /etc/pam.d.
# LICENCES is the folder under PREFIX for the licences and credits. Systems that can leave out share/doc
# (Arch, Fedora) have share/licenses for them.
set -eu
src=$(cd "$(dirname "$0")/.." && pwd)
prefix=${PREFIX:-/usr/local} etc=${SYSCONFDIR:-/etc} dest=${DESTDIR:-} bin=${BIN:-$src/target/release/pshell}
share=$prefix/share
lic=$prefix/${LICENCES:-share/doc/pshell}
if [ -z "${PAM:-}" ]; then
	for PAM in common-auth system-auth base-auth; do [ -e "/etc/pam.d/$PAM" ] && break; done
fi
account=$PAM; [ "$PAM" = common-auth ] && account=common-account

umask 022
put() { mkdir -p "$dest$(dirname "$3")"; sed "s|@BIN@|$prefix/bin|g; s|@AUTH@|$PAM|g; s|@ACCOUNT@|$account|g" "$src/$2" >"$dest$3"; chmod "$1" "$dest$3"; }
mkdir -p "$dest$prefix/bin" "$dest$share/pshell/wallpapers"
cp "$bin" "$dest$prefix/bin/pshell"; chmod 755 "$dest$prefix/bin/pshell"
cp "$src"/data/wallpapers/*.jpg "$dest$share/pshell/wallpapers/"; chmod 644 "$dest$share"/pshell/wallpapers/*
put 755 session/pshell-session "$prefix/bin/pshell-session"
# greetd's settings on systems from before the rename start it by its old name.
for old in pshellmaterial pshellmaterial-session; do ln -sf "pshell${old#pshellmaterial}" "$dest$prefix/bin/$old"; done
put 644 session/pshell.desktop "$share/wayland-sessions/pshell.desktop"
# Dark mode for other apps from the shell, and choosing files from xdg-desktop-portal-gtk.
put 644 session/pshell-portals.conf "$share/xdg-desktop-portal/pshell-portals.conf"
put 644 session/pshell.portal "$share/xdg-desktop-portal/portals/pshell.portal"
put 644 session/pam "$etc/pam.d/pshell"
put 644 session/90-pshell.rules "$prefix/lib/udev/rules.d/90-pshell.rules"
put 644 session/greetd.toml "$share/doc/pshell/greetd.toml"
put 644 README.md "$share/doc/pshell/README.md"
put 644 docs/guide.md "$share/doc/pshell/guide.md"
put 644 data/wallpapers/README.md "$lic/wallpapers.md"
put 644 packaging/copyright "$lic/copyright"
put 644 packaging/licences.txt "$lic/licences.txt"
put 644 LICENSE "$lic/licences/AGPL-3.0-or-later.txt"
for l in "$src"/LICENSES/*; do put 644 "LICENSES/$(basename "$l")" "$lic/licences/$(basename "$l")"; done
put 644 data/logos/pshell.svg "$share/icons/hicolor/scalable/apps/pshell.svg"
