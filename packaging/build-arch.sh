#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds dist/pshell-VERSION-1-ARCH.pkg.tar.zst and tries it, in a throwaway Arch Linux: packaging/in.sh arch packaging/build-arch.sh
set -eu
cache=${CACHE:-/var/cache}
mkdir -p "$cache/pacman" "$cache/arara"
if [ -z "${NEWEST:-}" ]; then
	# The packages of the day the image was made, so that nothing changes until the image does.
	day=$(sed -n 's/^VERSION_ID=\(20..\)\(..\)\(..\)\..*/\1\/\2\/\3/p' /etc/os-release)
	[ "$day" ] || {
		echo "This image doesn't say of which day it is" >&2
		exit 1
	}
	echo "Server = https://archive.archlinux.org/repos/$day/\$repo/os/\$arch" >/etc/pacman.d/mirrorlist
fi
pacman -Syu --noconfirm --needed --cachedir "$cache/pacman" git rustup ncurses libxkbcommon inter-font >/dev/null
useradd -m builder
# Its terminal, of the version packaging/alpine/arara names, with its own PKGBUILD. It is built once and kept.
version=$(sed -n 's/^pkgver=//p' packaging/alpine/arara/APKBUILD)
if ! ls "$cache/arara/arara-$version"-*.pkg.tar.* >/dev/null 2>&1; then
	mkdir /home/builder/arara
	curl -fsSL --retry 5 "https://raw.githubusercontent.com/apexsur/arara/v$version/packaging/arch/PKGBUILD" |
		sed "s/^pkgver=.*/pkgver=$version/" >/home/builder/arara/PKGBUILD
	chown -R builder /home/builder
	su builder -c 'unset CARGO_HOME CARGO_TARGET_DIR && rustup -q default stable && cd ~/arara && makepkg -d'
	rm -f "$cache/arara"/*
	cp /home/builder/arara/arara-[0-9]*.pkg.tar.* "$cache/arara/"
fi
packaging/source.sh /home/builder
cp packaging/arch/PKGBUILD /home/builder/
mkdir -p "$cache/cargo"
chown -R builder /home/builder "$cache/cargo"
su builder -c 'unset CARGO_TARGET_DIR && rustup -q default stable && cd && makepkg -d'
mkdir -p dist
cp /home/builder/pshell-[0-9]*.pkg.tar.* "$cache/arara"/*.pkg.tar.* dist/
pacman -U --noconfirm --cachedir "$cache/pacman" dist/*.pkg.tar.* >/dev/null
packaging/smoke.sh
