#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds dist/pshell-VERSION-1.ARCH.rpm: packaging/build-rpm.sh [x86_64 | aarch64]
# Needs Rust and rpmbuild. BIN= takes a program that is already built, and HELPER= its pshell-usb.
set -eu
cd "$(dirname "$0")/.."
arch=${1:-$(uname -m)}
BIN=$(realpath "${BIN:-$(packaging/build.sh "$arch")}"); export BIN
HELPER=$(realpath "${HELPER:-$(dirname "$BIN")/pshell-usb}"); export HELPER
top=$(mktemp -d); trap 'rm -rf "$top"' EXIT
mkdir -p dist
rpmbuild -bb --target "$arch" --define "_topdir $top" --define "_rpmdir $top/out" --define "here $PWD" \
	--define "version_ $(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)" packaging/rpm/pshell.spec
cp "$top/out/$arch"/*.rpm dist/
