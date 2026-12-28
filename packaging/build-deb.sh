#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds dist/pshell_VERSION_ARCH.deb: packaging/build-deb.sh [arm64 | armhf | amd64]
# Needs Rust and dpkg-deb. BIN= takes a program that is already built, and HELPER= its pshell-usb.
set -eu
cd "$(dirname "$0")/.."
arch=${1:-$(dpkg --print-architecture)}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
BIN=${BIN:-$(packaging/build.sh "$arch")}; export BIN
# A program that isn't static needs the C library it was built with, or a newer one.
glibc=$(grep -ao 'GLIBC_2\.[0-9]*' "$BIN" | sed 's/GLIBC_//' | sort -uV | tail -1)
libc=${glibc:+"libc6 (>= $glibc), libgcc-s1, "}
root=$(mktemp -d); trap 'rm -rf "$root"' EXIT
chmod 755 "$root"
DESTDIR=$root PREFIX=/usr PAM=common-auth packaging/install.sh
mkdir "$root/DEBIAN"
# pshellmaterial was its name until 26.12.6.
cat >"$root/DEBIAN/control" <<C
Package: pshell
Version: $version
Architecture: $arch
Maintainer: apexsur <apexsur@users.noreply.github.com>
Section: x11
Priority: optional
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Homepage: https://github.com/apexsur/pShell
Provides: pshellmaterial (= $version)
Replaces: pshellmaterial
Conflicts: pshellmaterial
Depends: ${libc}dbus, fonts-inter | fonts-noto-core | fonts-dejavu-core, hicolor-icon-theme
Recommends: arara | poopterm, libegl1, libgles2, libgbm1, network-manager, modemmanager, greetd, fprintd, qt6ct, xdg-desktop-portal-gtk, libglib2.0-bin, fonts-inter, fonts-noto-color-emoji, pulseaudio-utils, pipewire-pulse, pipewire-bin, ocean-sound-theme
Suggests: polkitd, gstreamer1.0-pipewire, gstreamer1.0-plugins-base, gstreamer1.0-tools, libspa-0.2-libcamera, mpv, waydroid, feedbackd, firefox-esr, firefox-esr-mobile-config
Description: Android-style Material 3 shell for Linux phones and tablets
 Home screen, app drawer, quick settings, recent apps, lock screen, on-screen
 keyboard, phone, messages and other apps of its own, for touchscreens. It
 draws with the display hardware or the graphics chip where it can, needs
 neither, and gives GTK and Qt apps the same colours.
C
echo /etc/pam.d/pshell >"$root/DEBIAN/conffiles"
mkdir -p dist
dpkg-deb --root-owner-group -Zxz --build "$root" "dist/pshell_${version}_$arch.deb"
