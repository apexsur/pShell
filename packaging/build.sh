#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds the shell and prints where the program is: packaging/build.sh [arm64 | armhf | amd64]
# On 64-bit Linux with glibc, for that machine's own processor, it is an ordinary program, which can load Mesa and
# draw on the graphics chip. It needs a glibc at least as new as the one here, so build on an old system.
# Anything else, or STATIC=1, gives one static file that runs anywhere and never uses the chip. That needs only Rust,
# with the target added: rustup target add aarch64-unknown-linux-musl
set -eu
cd "$(dirname "$0")/.."
case ${1:-$(uname -m)} in
	arm64 | aarch64) target=aarch64-unknown-linux-musl ;;
	amd64 | x86_64) target=x86_64-unknown-linux-musl ;;
	# Rust's own armv7 target needs no NEON and 16 double registers, which is all a Tegra 2 has. Naming
	# that processor instead (target-cpu=cortex-a9) would use registers the chip doesn't have.
	armhf | armv7*) target=armv7-unknown-linux-musleabihf ;;
	*)
		echo "Unknown processor: $1" >&2; exit 1
		;;
esac
case $target in
	"$(uname -m)"-*)
		if [ "$(uname -s)" = Linux ] && [ -z "${STATIC:-}" ] && getconf GNU_LIBC_VERSION >/dev/null 2>&1; then
			target=${target%musl}gnu
			cargo build --release --locked --target "$target" >&2
			echo "${CARGO_TARGET_DIR:-target}/$target/release/pshell"
			exit
		fi
		;;
esac
lld=$(find "$(rustc --print sysroot)" -name rust-lld | head -1)
export "CARGO_TARGET_$(echo "$target" | tr a-z- A-Z_)_LINKER=$lld"
RUSTFLAGS="-C linker-flavor=ld.lld" cargo build --release --locked --target "$target" >&2
echo "${CARGO_TARGET_DIR:-target}/$target/release/pshell"
