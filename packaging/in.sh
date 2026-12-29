#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Runs a command in one of the systems of packaging/Dockerfile, with this folder as /w, as CI does:
#   packaging/in.sh program packaging/build.sh
#   packaging/in.sh alpine packaging/build-apk.sh
# NEWEST=1 takes that system's newest release instead. QUICK=1 hardly optimises, for packages nobody will install.
# CACHE=FOLDER keeps downloads and dependencies there for the next time. BIN and HELPER are passed on.
set -eu
cd "$(dirname "$0")/.."
name=$1; shift
image=$(sed -n "s/^FROM \(.*\) AS $name\$/\1/p" packaging/Dockerfile)
if [ -z "$image" ]; then
	echo "There is no $name in packaging/Dockerfile" >&2
	exit 1
fi
if [ "${NEWEST:-}" ]; then
	case $name in
		program) image=rust:1-bookworm ;;
		debian) image=debian:testing ;;
		fedora) image=fedora:rawhide ;;
		arch) image=archlinux:base-devel ;;
		alpine) image=alpine:edge ;;
	esac
fi
cache=${CACHE:-target/packages}
mkdir -p "$cache" dist
if [ "${QUICK:-}" ]; then
	set -- env CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_OPT_LEVEL=1 "$@"
fi
# Whatever the root of the container made belongs to whoever called this.
docker run --rm -v "$PWD:/w" -v "$(realpath "$cache"):/cache" -w /w -e CACHE=/cache -e CARGO_HOME=/cache/cargo \
	-e CARGO_TARGET_DIR=/cache/target -e CARGO_TERM_COLOR=never -e CARGO_NET_RETRY=10 -e NEWEST -e BIN -e HELPER \
	"$image" sh -c 'owner=$1; shift; "$@"; bad=$?; chown -R "$owner" dist /cache; exit $bad' sh "$(id -u):$(id -g)" "$@"
