#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Renders data/icons: tools/render/icons.sh, on a Mac with ImageMagick. Every icon in every style, twice: 256 and
# 128 pixels wide, each as six grey pictures below one another (see main.swift).
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
swiftc -O main.swift -o "$tmp/trace"
out=../../data/icons
# Carved, the terminal has the icon of Arara itself, data/icons/arara.webp.
icons="1:terminal 2:files 3:calculator 4:notes 5:music 6:gallery 7:clock 8:calendar 10:phone 11:messages 12:flick 14:settings 15:camera 16:recorder 17:monitor"
icons="$icons 18:weather 19:contacts 20:tasks 21:editor 22:converter 23:mines"
# What other people's apps wear, if someone likes that: see src/draw/family.rs.
icons="$icons 24:browser 25:mail 26:video 27:writer 28:sheet 29:slides 30:store 31:games 32:paint 33:code 34:books 35:key 36:maps 37:download"
# FORMS=line renders only that style, ICONS=15:camera only that icon.
one() { # style, number, name, files...
    local style=$1 n=$2 name=$3; shift 3
    [[ " ${FORMS:-carved glass line} " == *" $style "* ]] || return 0
    "$tmp/trace" 512 512 "${SAMPLES:-900}" 0,0,1,"$DIST",0,0,1 "$tmp/$style-$name.png" "$@" -D PARTS=1 -D "ICON=$n"
    # Each part gets smaller by itself, or they would run into one another.
    for size in 256 128; do
        dir=$out/$style; [ $size = 256 ] || dir=$dir/small; mkdir -p "$dir"
        magick "$tmp/$style-$name.png" -crop 512x512 +repage -filter Box -resize ${size}x$size -append -colorspace sRGB -quality 90 -define webp:method=6 "$dir/$name.webp"
    done
}
for i in ${ICONS:-$icons}; do
    [ "${i%:*}" = 1 ] || DIST=7 one carved "${i%:*}" "${i#*:}" shapes.metal icons.metal trace.metal &
    DIST=1 SAMPLES=64 one glass "${i%:*}" "${i#*:}" shapes.metal flat.metal -D LOOK=1 &
    DIST=1 SAMPLES=64 one line "${i%:*}" "${i#*:}" shapes.metal flat.metal -D LOOK=2 &
    wait
done
