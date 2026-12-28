#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Renders our own wallpapers to data/wallpapers: tools/render/walls.sh [NAMES], on a Mac with ImageMagick.
# Each comes twice, for screens that are taller and for those that are wider: NAME-tall.jpg and NAME-wide.jpg.
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
swiftc -O main.swift -o "$tmp/trace"
all="plumage:1 andes:2 andes-day:3 southern-cross:4 lenses:5 mosaic:6 dunes:7 terraces:8 sol:9 tide:10 leaves:11 dahlia:12 arcs:13 moonrise:14"
for i in $all; do
    name=${i%:*}
    [ $# = 0 ] || [[ " $* " == *" $name "* ]] || continue
    for form in "tall 1260 2520 1.6" "wide 2304 1440 1"; do
        read -r way w h zoom <<< "$form"
        "$tmp/trace" $w $h "${SAMPLES:-360}" 0,0,$zoom,9,0,0,1.1 "$tmp/a.png" shapes.metal walls.metal trace.metal -D "SCENE=${i#*:}"
        # What noise is left goes, edges stay.
        magick "$tmp/a.png" -bilateral-blur 7x7+3%+3% -strip -sampling-factor 4:4:4 -quality 84 "../../data/wallpapers/$name-$way.jpg"
        echo "$name $way"
    done
done
