#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Installs the package in dist/ on this system, a throwaway one, and draws a few screens with it: try.sh [armhf]
set -eu
export DEBIAN_FRONTEND=noninteractive
if command -v apt-get >/dev/null; then apt-get -o Acquire::Retries=5 update -q >/dev/null; fi
if [ "${1:-}" = armhf ]; then
	# Another processor's package is only unpacked, and an emulator runs what is in it.
	apt-get install -y -q --no-install-recommends qemu-user fonts-inter >/dev/null
	root=$(mktemp -d)
	dpkg-deb -x dist/*_armhf.deb "$root"
	export PATH="$root/usr/bin:$PATH" PSHELL_SMOKE_RUNNER=qemu-arm
elif command -v apt-get >/dev/null; then
	apt-get install -y -q --no-install-recommends ./dist/*.deb >/dev/null
else
	dnf install -y -q --setopt=install_weak_deps=False dist/*.rpm
fi
packaging/smoke.sh
