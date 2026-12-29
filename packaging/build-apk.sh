#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds dist/pshell-VERSION-r0.apk and tries it, in a throwaway Alpine: packaging/in.sh alpine packaging/build-apk.sh
set -eu
cache=${CACHE:-/var/cache}
mkdir -p "$cache/apk" "$cache/arara" "$cache/cargo"
apk add -q --cache-dir "$cache/apk" alpine-sdk cargo rustup ncurses wayland-dev libxkbcommon-dev libx11-dev
adduser -D builder
addgroup builder abuild
su builder -c 'abuild-keygen -an -q'
find /home/builder /root -name '*.rsa.pub' -exec install -m644 {} /etc/apk/keys/ \; # its folder differs between abuild versions
mkdir -p /home/builder/pkg/pshell /home/builder/pkg/arara /var/cache/distfiles
chmod 777 /var/cache/distfiles
# Arara, which comes with it, first. It is built once and kept.
version=$(sed -n 's/^pkgver=//p' packaging/alpine/arara/APKBUILD)
if ! [ -e "$cache/arara/arara-$version-r0.apk" ]; then
	cp packaging/alpine/arara/APKBUILD /home/builder/pkg/arara/
	chown -R builder /home/builder
	su builder -c 'unset CARGO_HOME CARGO_TARGET_DIR && cd ~/pkg/arara && abuild checksum && abuild -d -P ~/out'
	rm -f "$cache/arara"/*
	find /home/builder/out -name 'arara-[0-9]*.apk' -exec cp {} "$cache/arara/" \;
fi
packaging/source.sh /var/cache/distfiles
chmod 644 /var/cache/distfiles/*
cp packaging/alpine/APKBUILD /home/builder/pkg/pshell/
chown -R builder /home/builder "$cache/cargo"
su builder -c 'unset CARGO_TARGET_DIR && cd ~/pkg/pshell && abuild checksum && abuild -d -P ~/out'
mkdir -p dist
find /home/builder/out -name 'pshell-[0-9]*.apk' -exec cp {} dist/ \;
cp "$cache/arara"/*.apk dist/
apk add -q --cache-dir "$cache/apk" --allow-untrusted dist/*.apk
packaging/smoke.sh
